use crate::{VideoCodec, bitstream::sequence};
use incular_platform::PhysicalSize;
use proptest::prelude::*;

struct Case {
    codec: VideoCodec,
    /// The sequence header of H.264 or H.265, or else how the key frame starts.
    header: &'static [u8],
    size: (u32, u32),
    bit_depth: u8,
    profile: u8,
    reordered: u8,
    name: &'static str,
}

/// How real encoders start, and what `ffprobe` and `ffmpeg`'s DASH manifests
/// say of it. Only the level of VP9, which no packet has, is that of 60 frames a
/// second here.
#[rustfmt::skip]
const CASES: &[Case] = &[
    // x264, High, with B-frames; 1088 rows are stored.
    Case { codec: VideoCodec::H264, header: &[0x67, 0x64, 0x00, 0x28, 0xac, 0xd9, 0x40, 0x78, 0x02, 0x27, 0xe5, 0xc0, 0x44, 0x00, 0x00, 0x03, 0x00, 0x04, 0x00, 0x00, 0x03, 0x00, 0xf0, 0x3c, 0x60, 0xc6, 0x58], size: (1920, 1080), bit_depth: 8, profile: 100, reordered: 2, name: "avc1.640028" },
    // x264, High, without B-frames.
    Case { codec: VideoCodec::H264, header: &[0x67, 0x64, 0x00, 0x28, 0xac, 0xb2, 0x00, 0xf0, 0x04, 0x4f, 0xcb, 0x80, 0x88, 0x00, 0x00, 0x03, 0x00, 0x08, 0x00, 0x00, 0x03, 0x01, 0xe0, 0x78, 0xc1, 0x92, 0x40], size: (1920, 1080), bit_depth: 8, profile: 100, reordered: 0, name: "avc1.640028" },
    // x264, Constrained Baseline.
    Case { codec: VideoCodec::H264, header: &[0x67, 0x42, 0xc0, 0x1f, 0xd9, 0x00, 0x50, 0x05, 0xbb, 0x01, 0x10, 0x00, 0x00, 0x03, 0x00, 0x10, 0x00, 0x00, 0x03, 0x03, 0xc0, 0xf1, 0x83, 0x24, 0x80], size: (1280, 720), bit_depth: 8, profile: 66, reordered: 0, name: "avc1.42C01F" },
    // x264, High 10.
    Case { codec: VideoCodec::H264, header: &[0x67, 0x6e, 0x00, 0x1e, 0xa6, 0xcd, 0x94, 0x0a, 0x02, 0xff, 0x97, 0x01, 0x10, 0x00, 0x00, 0x03, 0x00, 0x10, 0x00, 0x00, 0x03, 0x03, 0xc0, 0xf1, 0x62, 0xd9, 0x60], size: (640, 360), bit_depth: 10, profile: 110, reordered: 2, name: "avc1.6E001E" },
    // x264, 4:4:4, where the crop counts single pixels.
    Case { codec: VideoCodec::H264, header: &[0x67, 0xf4, 0x00, 0x0d, 0x91, 0x9b, 0x28, 0x2a, 0x33, 0xc7, 0xc5, 0xe0, 0x22, 0x00, 0x00, 0x03, 0x00, 0x02, 0x00, 0x00, 0x03, 0x00, 0x78, 0x1e, 0x28, 0x53, 0x2c], size: (322, 182), bit_depth: 8, profile: 244, reordered: 2, name: "avc1.F4000D" },
    // x264, interlaced.
    Case { codec: VideoCodec::H264, header: &[0x67, 0x64, 0x00, 0x1f, 0xac, 0xd9, 0x40, 0xb4, 0x24, 0xd8, 0x08, 0x80, 0x00, 0x00, 0x03, 0x00, 0x80, 0x00, 0x00, 0x1e, 0x0f, 0x8b, 0x16, 0xcb], size: (720, 576), bit_depth: 8, profile: 100, reordered: 2, name: "avc1.64001F" },
    // x265, Main.
    Case { codec: VideoCodec::H265, header: &[0x42, 0x01, 0x01, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x78, 0xa0, 0x03, 0xc0, 0x80, 0x10, 0xe5, 0x96, 0x56, 0x69, 0x24, 0xca, 0xf0, 0x16, 0x80, 0x80, 0x00, 0x00, 0x03, 0x00, 0x80, 0x00, 0x00, 0x0f, 0x04], size: (1920, 1080), bit_depth: 8, profile: 1, reordered: 2, name: "hvc1.1.6.L120.90" },
    // x265, Main 10.
    Case { codec: VideoCodec::H265, header: &[0x42, 0x01, 0x01, 0x02, 0x20, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x78, 0xa0, 0x03, 0xc0, 0x80, 0x10, 0xe4, 0xd9, 0x65, 0x66, 0x92, 0x4c, 0xaf, 0x01, 0x68, 0x08, 0x00, 0x00, 0x03, 0x00, 0x08, 0x00, 0x00, 0x03, 0x00, 0xf0, 0x40], size: (1920, 1080), bit_depth: 10, profile: 2, reordered: 2, name: "hvc1.2.4.L120.90" },
    // x265, Main with two temporal layers.
    Case { codec: VideoCodec::H265, header: &[0x42, 0x01, 0x02, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x78, 0x00, 0x00, 0xa0, 0x03, 0xc0, 0x80, 0x10, 0xe5, 0x96, 0x56, 0x62, 0xb3, 0x49, 0x26, 0x57, 0x80, 0xb4, 0x04, 0x00, 0x00, 0x03, 0x00, 0x04, 0x00, 0x00, 0x03, 0x00, 0x78, 0x20], size: (1920, 1080), bit_depth: 8, profile: 1, reordered: 2, name: "hvc1.1.6.L120.90" },
    // libvpx.
    Case { codec: VideoCodec::Vp8, header: &[0xd0, 0x67, 0x00, 0x9d, 0x01, 0x2a, 0x42, 0x01, 0xb4, 0x00, 0x00, 0x07, 0x08, 0x85, 0x85, 0x88], size: (322, 180), bit_depth: 8, profile: 0, reordered: 0, name: "vp8" },
    // libvpx.
    Case { codec: VideoCodec::Vp9, header: &[0x82, 0x49, 0x83, 0x42, 0x00, 0x77, 0xf0, 0x43, 0x76, 0x06, 0x38, 0x24, 0x1c, 0x18, 0x4a, 0x18], size: (1920, 1080), bit_depth: 8, profile: 0, reordered: 0, name: "vp09.00.41.08" },
    // libvpx, 10 bits.
    Case { codec: VideoCodec::Vp9, header: &[0x92, 0x49, 0x83, 0x42, 0x00, 0x27, 0xf8, 0x16, 0x7b, 0x03, 0x1c, 0x12, 0x0e, 0x0c, 0x2c, 0x0c], size: (1280, 720), bit_depth: 10, profile: 2, reordered: 0, name: "vp09.02.40.10" },
    // libvpx, 4:4:4.
    Case { codec: VideoCodec::Vp9, header: &[0xa2, 0x49, 0x83, 0x42, 0x00, 0x02, 0x82, 0x01, 0x66, 0xc0, 0xc7, 0x04, 0x83, 0x83, 0x09, 0x40], size: (322, 180), bit_depth: 8, profile: 1, reordered: 0, name: "vp09.01.21.08" },
    // libaom.
    Case { codec: VideoCodec::Av1, header: &[0x12, 0x00, 0x0a, 0x0b, 0x00, 0x00, 0x00, 0x42, 0xab, 0xbf, 0xc3, 0x73, 0x2b, 0xe4, 0x01, 0x32, 0xb4, 0xda, 0x01, 0x10], size: (1920, 1080), bit_depth: 8, profile: 0, reordered: 0, name: "av01.0.08M.08" },
    // libaom, 10 bits.
    Case { codec: VideoCodec::Av1, header: &[0x12, 0x00, 0x0a, 0x0b, 0x00, 0x00, 0x00, 0x42, 0xab, 0xbf, 0xc3, 0x73, 0x2b, 0xe5, 0x01, 0x32, 0xa3, 0xd7, 0x01, 0x10], size: (1920, 1080), bit_depth: 10, profile: 0, reordered: 0, name: "av01.0.08M.10" },
    // libaom, with the time of a frame.
    Case { codec: VideoCodec::Av1, header: &[0x12, 0x00, 0x0a, 0x14, 0x04, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x7b, 0x00, 0x00, 0x08, 0x55, 0x77, 0xf8, 0x6e, 0x65, 0x7c, 0x80, 0x20, 0x32, 0xb4, 0xda, 0x01], size: (1920, 1080), bit_depth: 8, profile: 0, reordered: 0, name: "av01.0.08M.08" },
    // libaom, a still picture with the short header.
    Case { codec: VideoCodec::Av1, header: &[0x12, 0x00, 0x0a, 0x07, 0x18, 0x21, 0xe8, 0x36, 0x6d, 0x80, 0x40, 0x32, 0xaf, 0x0b, 0x4c, 0x80], size: (322, 180), bit_depth: 8, profile: 0, reordered: 0, name: "av01.0.00M.08" },
    // SVT-AV1.
    Case { codec: VideoCodec::Av1, header: &[0x12, 0x00, 0x0a, 0x0b, 0x00, 0x00, 0x00, 0x2d, 0x4c, 0xff, 0xb3, 0xc4, 0xaf, 0x94, 0x04, 0x32, 0xe1, 0xc7, 0x01, 0x10], size: (1280, 720), bit_depth: 10, profile: 0, reordered: 0, name: "av01.0.05M.10" },
    // rav1e, which leaves the level open.
    Case { codec: VideoCodec::Av1, header: &[0x12, 0x00, 0x0a, 0x0e, 0x00, 0x00, 0x00, 0xfa, 0x1e, 0x7f, 0x66, 0x21, 0x0a, 0x88, 0x10, 0x10, 0x10, 0xa0, 0x32, 0xf9], size: (320, 180), bit_depth: 8, profile: 0, reordered: 0, name: "av01.0.31M.08" },
];

/// A key frame with this header.
fn key_frame(codec: VideoCodec, header: &[u8]) -> Vec<u8> {
    match codec {
        VideoCodec::H264 => [&[0, 0, 0, 1], header, &[0, 0, 1, 0x65, 0x88]].concat(),
        VideoCodec::H265 => [&[0, 0, 0, 1], header, &[0, 0, 1, 0x28, 0x01, 0xaf]].concat(),
        _ => header.to_vec(),
    }
}

#[test]
fn headers_of_real_encoders() {
    for case in CASES {
        let found = sequence(case.codec, &key_frame(case.codec, case.header));
        let found = found.unwrap_or_else(|| panic!("{:?} {}", case.codec, case.name));
        assert_eq!(found.name, case.name);
        assert_eq!(
            found.size,
            PhysicalSize::new(case.size.0, case.size.1),
            "{}",
            case.name
        );
        assert_eq!(
            (found.bit_depth, found.profile, found.reordered),
            (case.bit_depth, case.profile, case.reordered),
            "{:?} {}",
            case.codec,
            case.name,
        );
    }
}

#[test]
fn a_header_alone_is_no_key_frame() {
    for case in CASES {
        if matches!(case.codec, VideoCodec::H264 | VideoCodec::H265) {
            let header = [&[0, 0, 1], case.header].concat();
            assert_eq!(sequence(case.codec, &header), None);
        }
    }
    // Nor is a key frame without one.
    assert_eq!(sequence(VideoCodec::H264, &[0, 0, 1, 0x65, 0x88]), None);
}

#[test]
fn later_frames_of_real_encoders_are_no_key_frames() {
    for (codec, packet) in [
        (
            VideoCodec::Vp8,
            &[0x31, 0x18, 0, 0x10, 0x10, 0xfc, 0, 0x1e, 0xb2, 0x5f, 0x36][..],
        ),
        (
            VideoCodec::Vp9,
            &[0x86, 0x00, 0x40, 0x92, 0xf0, 0xc1, 0x40, 0x06],
        ),
        // A temporal delimiter and a frame.
        (VideoCodec::Av1, &[0x12, 0, 0x32, 3, 0x30, 1, 2]),
    ] {
        assert_eq!(sequence(codec, packet), None, "{codec:?}");
    }
}

#[derive(Default)]
struct Writer(Vec<bool>);

impl Writer {
    fn bits(&mut self, number: u32, bits: u32) -> &mut Self {
        self.0
            .extend((0..bits).rev().map(|bit| number >> bit & 1 == 1));
        self
    }

    fn golomb(&mut self, number: u32) -> &mut Self {
        let bits = (number + 1).ilog2();
        self.bits(0, bits).bits(number + 1, bits + 1)
    }

    /// With the bit that ends a unit, so that no zero is lost.
    fn unit(&mut self) -> Vec<u8> {
        self.0.push(true);
        self.0.resize(self.0.len().next_multiple_of(8), false);
        let mut unit = Vec::new();
        for bits in self.0.chunks(8) {
            let byte = bits.iter().fold(0, |byte, bit| byte << 1 | u8::from(*bit));
            // Nothing in a unit may look like a start code.
            if byte <= 3 && unit.ends_with(&[0, 0]) {
                unit.push(3);
            }
            unit.push(byte);
        }
        unit
    }
}

/// High profile up to its scaling lists.
fn high() -> Writer {
    let mut writer = Writer::default();
    writer.bits(0x67, 8).bits(0x64_0028, 24).golomb(0);
    writer.golomb(1).golomb(0).golomb(0).bits(0, 1);
    writer
}

/// The rest of a header, of 32 by 16 pixels, without a promise about the order.
fn end(writer: &mut Writer, references: u32) -> Vec<u8> {
    writer
        .golomb(0)
        .golomb(0)
        .golomb(0)
        .golomb(references)
        .bits(0, 1);
    writer.golomb(1).golomb(0).bits(0b1100, 4).unit()
}

#[test]
fn scaling_lists_are_skipped() {
    let mut writer = high();
    // Eight lists: one with every step, one that ends at once, no others.
    writer.bits(1, 1).bits(1, 1);
    for _ in 0..16 {
        writer.golomb(1);
    }
    // -8 makes the first step zero, and the rest is not there.
    writer.bits(1, 1).golomb(16).bits(0, 6);
    let header = end(&mut writer, 3);
    let found = sequence(VideoCodec::H264, &key_frame(VideoCodec::H264, &header)).unwrap();
    assert_eq!(found.size, PhysicalSize::new(32, 16));
    assert_eq!(found.reordered, 3);
}

#[test]
fn numbers_no_encoder_writes_do_no_harm() {
    // A step of the largest number.
    let mut writer = high();
    writer.bits(1, 1).bits(1, 1).golomb(1).golomb(u32::MAX - 2);
    let header = end(&mut writer, 0);
    _ = sequence(VideoCodec::H264, &key_frame(VideoCodec::H264, &header));

    // More bits a sample than there are numbers.
    let mut writer = Writer::default();
    writer.bits(0x67, 8).bits(0x64_0028, 24).golomb(0);
    writer.golomb(1).golomb(u32::MAX - 2).golomb(0).bits(0, 2);
    let header = end(&mut writer, 0);
    assert_eq!(
        sequence(VideoCodec::H264, &key_frame(VideoCodec::H264, &header)),
        None
    );

    // More references than any decoder keeps.
    let header = end(high().bits(0, 1), 1000);
    let found = sequence(VideoCodec::H264, &key_frame(VideoCodec::H264, &header));
    assert_eq!(found.unwrap().reordered, 16);
}

#[test]
fn a_cut_header_never_panics() {
    for case in CASES {
        for length in 0..case.header.len() {
            _ = sequence(case.codec, &key_frame(case.codec, &case.header[..length]));
        }
    }
}

proptest! {
    #[test]
    fn a_damaged_header_never_panics(
        index in 0..CASES.len(),
        changes in prop::collection::vec((0_usize..48, any::<u8>()), 1..6),
    ) {
        let case = &CASES[index];
        let mut header = case.header.to_vec();
        for (place, byte) in changes {
            // The kind of a unit stays, so that it is read at all.
            let place = 2 + place % (header.len() - 2);
            header[place] = byte;
        }
        if let Some(found) = sequence(case.codec, &key_frame(case.codec, &header)) {
            prop_assert!(!found.size.is_zero() && found.bit_depth >= 8 && found.reordered <= 16);
        }
    }

    #[test]
    fn random_bytes_never_panic(
        index in 0..CASES.len(),
        kept in 1_usize..8,
        bytes in prop::collection::vec(prop_oneof![Just(0_u8), any::<u8>()], 0..120),
    ) {
        let case = &CASES[index];
        let start = &case.header[..kept.min(case.header.len())];
        _ = sequence(case.codec, &key_frame(case.codec, &[start, &bytes].concat()));
        _ = sequence(case.codec, &bytes);
    }
}
