//! The names that browsers have for codecs, with a profile and a level.

use crate::VideoCodec;
use incular_platform::PhysicalSize;

/// As a name has it, with the most pixels in a picture and in a second.
type Level = (&'static str, u64, u64);

/// H.264, table A-1, whose blocks have 256 pixels.
const H264: [Level; 10] = [
    ("1F", 3_600 * 256, 108_000 * 256),
    ("20", 5_120 * 256, 216_000 * 256),
    ("28", 8_192 * 256, 245_760 * 256),
    ("2A", 8_704 * 256, 522_240 * 256),
    ("32", 22_080 * 256, 589_824 * 256),
    ("33", 36_864 * 256, 983_040 * 256),
    ("34", 36_864 * 256, 2_073_600 * 256),
    ("3C", 139_264 * 256, 4_177_920 * 256),
    ("3D", 139_264 * 256, 8_355_840 * 256),
    ("3E", 139_264 * 256, 16_711_680 * 256),
];

/// H.265, tables A.8 and A.9.
const H265: [Level; 9] = [
    ("93", 983_040, 33_177_600),
    ("120", 2_228_224, 66_846_720),
    ("123", 2_228_224, 133_693_440),
    ("150", 8_912_896, 267_386_880),
    ("153", 8_912_896, 534_773_760),
    ("156", 8_912_896, 1_069_547_520),
    ("180", 35_651_584, 1_069_547_520),
    ("183", 35_651_584, 2_139_095_040),
    ("186", 35_651_584, 4_278_190_080),
];

/// The levels of the VP9 bitstream, annex A.
const VP9: [Level; 10] = [
    ("30", 552_960, 20_736_000),
    ("31", 983_040, 36_864_000),
    ("40", 2_228_224, 83_558_400),
    ("41", 2_228_224, 160_432_128),
    ("50", 8_912_896, 311_951_360),
    ("51", 8_912_896, 588_251_136),
    ("52", 8_912_896, 1_176_502_272),
    ("60", 35_651_584, 1_176_502_272),
    ("61", 35_651_584, 2_353_004_544),
    ("62", 35_651_584, 4_706_009_088),
];

/// AV1, section A.3.
const AV1: [Level; 10] = [
    ("04", 665_856, 19_975_680),
    ("05", 1_065_024, 31_950_720),
    ("08", 2_359_296, 70_778_880),
    ("09", 2_359_296, 141_557_760),
    ("12", 8_912_896, 267_386_880),
    ("13", 8_912_896, 534_773_760),
    ("14", 8_912_896, 1_069_547_520),
    ("16", 35_651_584, 1_069_547_520),
    ("17", 35_651_584, 2_139_095_040),
    ("18", 35_651_584, 4_278_190_080),
];

/// The lowest that is enough, and the highest for encoders that ask for more,
/// because of the bits a second.
fn levels(levels: &[Level], size: PhysicalSize, frame_rate: u32) -> [&'static str; 2] {
    let whole_blocks = |side: u32| u64::from(side).next_multiple_of(16);
    let pixels = whole_blocks(size.width) * whole_blocks(size.height);
    let rate = pixels * u64::from(frame_rate);
    let highest = levels[levels.len() - 1].0;
    let enough = levels
        .iter()
        .find(|(_, most, most_rate)| pixels <= *most && rate <= *most_rate);
    [enough.map_or(highest, |level| level.0), highest]
}

/// What an encoder may be asked for, the best first.
pub(super) fn encoded(codec: VideoCodec, size: PhysicalSize, frame_rate: u32) -> Vec<String> {
    let (table, names): (&[Level], &[(&str, &str)]) = match codec {
        VideoCodec::Vp8 => return vec!["vp8".to_owned()],
        // The profiles High, Main and Constrained Baseline.
        VideoCodec::H264 => (
            &H264,
            &[("avc1.6400", ""), ("avc1.4D00", ""), ("avc1.42E0", "")],
        ),
        VideoCodec::H265 => (&H265, &[("hvc1.1.6.L", ".B0"), ("hev1.1.6.L", ".B0")]),
        VideoCodec::Vp9 => (&VP9, &[("vp09.00.", ".08")]),
        VideoCodec::Av1 => (&AV1, &[("av01.0.", "M.08")]),
    };
    let levels = levels(table, size, frame_rate).into_iter();
    levels
        .flat_map(|level| {
            let names = names.iter();
            names.map(move |(start, end)| format!("{start}{level}{end}"))
        })
        .collect()
}

/// The names of a stream with this one. Some browsers know H.265 only as
/// `hev1`, which has its headers in the packets, as here.
pub(super) fn decoded(name: &str) -> Vec<String> {
    let other = name.strip_prefix("hvc1").map(|rest| format!("hev1{rest}"));
    [Some(name.to_owned()), other]
        .into_iter()
        .flatten()
        .collect()
}
