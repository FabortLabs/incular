//! What a key frame says of the pictures that follow it.

use super::{bits::Bits, nal};
use crate::{VideoCodec, test_codecs::TestPacket};
use incular_platform::PhysicalSize;

/// The traits of a stream that a decoder is set up for.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code, reason = "each system wants some of them")]
pub(crate) struct Sequence {
    /// The size to show, without padding.
    pub(crate) size: PhysicalSize,
    pub(crate) bit_depth: u8,
    pub(crate) profile: u8,
    /// How many pictures may come before one that is shown earlier.
    pub(crate) reordered: u8,
    /// The name that browsers and `Content-Type`s have for it, like
    /// `avc1.42E01E`.
    pub(crate) name: String,
}

/// Reads the header of a packet, in Annex B for H.264 and H.265. `None` unless
/// decoding can start with it.
pub(crate) fn sequence(codec: VideoCodec, packet: &[u8]) -> Option<Sequence> {
    if let Some(TestPacket { is_key, traits, .. }) = TestPacket::read(packet) {
        return is_key.then(|| Sequence {
            size: PhysicalSize::new(traits.0, traits.1),
            bit_depth: 8,
            profile: 0,
            reordered: 0,
            name: String::new(),
        });
    }
    match codec {
        VideoCodec::H264 | VideoCodec::H265 => {
            let (mut header, mut is_key) = (None, false);
            for unit in nal::units(packet) {
                if nal::is_sequence_header(codec, unit) {
                    header = Some(unit);
                }
                if nal::is_key(codec, unit) {
                    is_key = true;
                    break;
                }
            }
            let header = header.filter(|_| is_key)?;
            if codec == VideoCodec::H264 {
                h264(header)
            } else {
                h265(header)
            }
        }
        VideoCodec::Vp8 => vp8(packet),
        VideoCodec::Vp9 => vp9(packet),
        VideoCodec::Av1 => av1(packet),
    }
}

/// `size` without so many pixels at the sides.
fn cut(width: u32, height: u32, less_width: u32, less_height: u32) -> Option<PhysicalSize> {
    let size = PhysicalSize::new(
        width.checked_sub(less_width)?,
        height.checked_sub(less_height)?,
    );
    (!size.is_zero()).then_some(size)
}

/// `bit_depth_luma_minus8`. No profile has more than 16 bits.
fn read_bit_depth(bits: &mut Bits<'_>) -> Option<u8> {
    let more = bits.golomb()?;
    (more <= 8).then(|| 8 + more as u8)
}

/// What the largest buffer for decoded pictures holds.
const MOST_REORDERED: u32 = 16;

/// `seq_parameter_set_rbsp`, H.264 section 7.3.2.1.
fn h264(unit: &[u8]) -> Option<Sequence> {
    let mut bits = Bits::of_nal(unit.get(1..)?);
    let (profile, constraints, level) = (bits.byte()?, bits.byte()?, bits.byte()?);
    bits.golomb()?;
    let (mut chroma, mut bit_depth, mut is_separate) = (1, 8_u8, false);
    if matches!(
        profile,
        100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135
    ) {
        chroma = bits.golomb()?;
        if chroma == 3 {
            is_separate = bits.bit()?;
        }
        bit_depth = read_bit_depth(&mut bits)?;
        bits.golomb()?;
        bits.bit()?;
        if bits.bit()? {
            for list in 0..if chroma == 3 { 12 } else { 8 } {
                if bits.bit()? {
                    skip_scaling_list(&mut bits, if list < 6 { 16 } else { 64 })?;
                }
            }
        }
    }
    bits.golomb()?;
    let order = bits.golomb()?;
    if order == 0 {
        bits.golomb()?;
    } else if order == 1 {
        bits.bit()?;
        bits.signed_golomb()?;
        bits.signed_golomb()?;
        for _ in 0..bits.golomb()? {
            bits.signed_golomb()?;
        }
    }
    let references = bits.golomb()?;
    bits.bit()?;
    let blocks_wide = bits.golomb()?.checked_add(1)?;
    let units_high = bits.golomb()?.checked_add(1)?;
    let only_frames = bits.bit()?;
    if !only_frames {
        bits.bit()?;
    }
    bits.bit()?;
    let fields = if only_frames { 1 } else { 2 };
    let width = blocks_wide.checked_mul(16)?;
    let height = units_high.checked_mul(16 * fields)?;
    let (mut less_width, mut less_height) = (0, 0);
    if bits.bit()? {
        let (across, down) = match chroma {
            1 if !is_separate => (2, 2),
            2 => (2, 1),
            _ => (1, 1),
        };
        let mut pair = |unit: u32| {
            let sum = bits.golomb()?.checked_add(bits.golomb()?)?;
            sum.checked_mul(unit)
        };
        less_width = pair(across)?;
        less_height = pair(down * fields)?;
    }
    let promised = if bits.bit()? {
        h264_reordered(&mut bits)
    } else {
        None
    };
    // Pictures come in the order in which they are shown with order type 2,
    // and in profiles without B-frames.
    let reordered = promised.unwrap_or(match (order, profile) {
        (2, _) | (_, 66) => 0,
        _ => references.max(1),
    });
    Some(Sequence {
        size: cut(width, height, less_width, less_height)?,
        bit_depth,
        profile,
        reordered: reordered.min(MOST_REORDERED) as u8,
        name: format!("avc1.{profile:02X}{constraints:02X}{level:02X}"),
    })
}

fn skip_scaling_list(bits: &mut Bits<'_>, length: usize) -> Option<()> {
    let (mut last, mut next) = (8_i32, 8);
    for _ in 0..length {
        if next != 0 {
            next = last.wrapping_add(bits.signed_golomb()?).rem_euclid(256);
        }
        if next != 0 {
            last = next;
        }
    }
    Some(())
}

/// `max_num_reorder_frames` of `vui_parameters`, H.264 section E.1.1.
fn h264_reordered(bits: &mut Bits<'_>) -> Option<u32> {
    if bits.bit()? && bits.number(8)? == 255 {
        bits.skip(32);
    }
    if bits.bit()? {
        bits.skip(1);
    }
    if bits.bit()? {
        bits.skip(4);
        if bits.bit()? {
            bits.skip(24);
        }
    }
    if bits.bit()? {
        bits.golomb()?;
        bits.golomb()?;
    }
    if bits.bit()? {
        bits.skip(65);
    }
    let mut has_buffers = false;
    for _ in 0..2 {
        if bits.bit()? {
            has_buffers = true;
            let count = bits.golomb()?;
            bits.skip(8);
            for _ in 0..=count.min(31) {
                bits.golomb()?;
                bits.golomb()?;
                bits.skip(1);
            }
            bits.skip(20);
        }
    }
    if has_buffers {
        bits.skip(1);
    }
    bits.skip(1);
    if !bits.bit()? {
        return None;
    }
    bits.skip(1);
    for _ in 0..4 {
        bits.golomb()?;
    }
    bits.golomb()
}

/// `seq_parameter_set_rbsp`, H.265 section 7.3.2.2.
fn h265(unit: &[u8]) -> Option<Sequence> {
    let mut bits = Bits::of_nal(unit.get(2..)?);
    bits.skip(4);
    let layers = bits.number(3)?;
    bits.skip(1);

    let space = bits.number(2)?;
    let is_high_tier = bits.bit()?;
    let profile = bits.number(5)?;
    let compatible = bits.number(32)?;
    let mut constraints = [0; 6];
    for byte in &mut constraints {
        *byte = bits.byte()?;
    }
    let level = bits.byte()?;
    let mut has = [(false, false); 8];
    for layer in &mut has[..layers as usize] {
        *layer = (bits.bit()?, bits.bit()?);
    }
    if layers > 0 {
        bits.skip(2 * (8 - layers as usize));
    }
    for (has_profile, has_level) in &has[..layers as usize] {
        bits.skip(if *has_profile { 88 } else { 0 } + if *has_level { 8 } else { 0 });
    }

    bits.golomb()?;
    let chroma = bits.golomb()?;
    let is_separate = chroma == 3 && bits.bit()?;
    let (width, height) = (bits.golomb()?, bits.golomb()?);
    let (mut less_width, mut less_height) = (0, 0);
    if bits.bit()? {
        let (across, down) = match chroma {
            1 if !is_separate => (2, 2),
            2 => (2, 1),
            _ => (1, 1),
        };
        let mut pair = |unit: u32| {
            let sum = bits.golomb()?.checked_add(bits.golomb()?)?;
            sum.checked_mul(unit)
        };
        less_width = pair(across)?;
        less_height = pair(down)?;
    }
    let bit_depth = read_bit_depth(&mut bits)?;
    bits.golomb()?;
    bits.golomb()?;
    // Said for each layer or once. The last one counts.
    let each = bits.bit()?;
    let mut reordered = 0;
    for _ in if each { 0 } else { layers }..=layers {
        bits.golomb()?;
        reordered = bits.golomb()?;
        bits.golomb()?;
    }

    let space = ["", "A", "B", "C"][space as usize];
    let tier = if is_high_tier { 'H' } else { 'L' };
    let mut name = format!(
        "hvc1.{space}{profile}.{:X}.{tier}{level}",
        compatible.reverse_bits()
    );
    let used = constraints.iter().rposition(|byte| *byte != 0);
    for byte in &constraints[..used.map_or(0, |last| last + 1)] {
        name.push_str(&format!(".{byte:X}"));
    }
    Some(Sequence {
        size: cut(width, height, less_width, less_height)?,
        bit_depth,
        profile: profile as u8,
        reordered: reordered.min(MOST_REORDERED) as u8,
        name,
    })
}

/// The frame header of RFC 6386, section 9.1.
fn vp8(packet: &[u8]) -> Option<Sequence> {
    let [
        first,
        _,
        _,
        0x9d,
        0x01,
        0x2a,
        wide_low,
        wide_high,
        high_low,
        high_high,
        ..,
    ] = *packet
    else {
        return None;
    };
    if first & 1 != 0 {
        return None;
    }
    // The upper two bits ask for scaling.
    let side = |low, high| u32::from(u16::from_le_bytes([low, high]) & 0x3fff);
    Some(Sequence {
        size: cut(side(wide_low, wide_high), side(high_low, high_high), 0, 0)?,
        bit_depth: 8,
        profile: 0,
        reordered: 0,
        name: "vp8".to_owned(),
    })
}

/// `uncompressed_header` of the VP9 bitstream, section 6.2.
fn vp9(packet: &[u8]) -> Option<Sequence> {
    let mut bits = Bits::new(packet);
    if bits.number(2)? != 2 {
        return None;
    }
    let profile = bits.number(1)? | bits.number(1)? << 1;
    if profile == 3 {
        bits.skip(1);
    }
    // Shows a frame again, or is not a key frame.
    if bits.bit()? || bits.bit()? {
        return None;
    }
    bits.skip(2);
    if bits.number(24)? != 0x49_8342 {
        return None;
    }
    let bit_depth = match profile {
        0 | 1 => 8,
        _ if bits.bit()? => 12,
        _ => 10,
    };
    let is_rgb = bits.number(3)? == 7;
    if !is_rgb {
        bits.skip(1);
    }
    if profile & 1 == 1 {
        bits.skip(if is_rgb { 1 } else { 3 });
    }
    let (width, height) = (bits.number(16)? + 1, bits.number(16)? + 1);
    Some(Sequence {
        size: PhysicalSize::new(width, height),
        bit_depth,
        profile: profile as u8,
        reordered: 0,
        name: format!(
            "vp09.{profile:02}.{}.{bit_depth:02}",
            vp9_level(width, height)
        ),
    })
}

/// The stream does not say its level; the lowest for the size at 60 frames a
/// second.
fn vp9_level(width: u32, height: u32) -> u32 {
    match u64::from(width) * u64::from(height) {
        0..=122_880 => 21,
        122_881..=245_760 => 30,
        245_761..=552_960 => 31,
        552_961..=983_040 => 40,
        983_041..=2_228_224 => 41,
        2_228_225..=8_912_896 => 51,
        _ => 61,
    }
}

/// The first sequence header of the packet, AV1 section 5.5. A packet has one
/// where decoding can start.
fn av1(packet: &[u8]) -> Option<Sequence> {
    let mut rest = packet;
    loop {
        let (&header, after) = rest.split_first()?;
        let after = after.get(usize::from(header >> 2 & 1)..)?;
        let (length, after) = if header & 2 == 0 {
            (after.len(), after)
        } else {
            leb128(after)?
        };
        let (unit, after) = after.split_at_checked(length)?;
        if header >> 3 & 0xf == 1 {
            return av1_sequence(unit);
        }
        rest = after;
    }
}

fn leb128(bytes: &[u8]) -> Option<(usize, &[u8])> {
    let mut number = 0;
    for (index, byte) in bytes.iter().enumerate().take(5) {
        number |= usize::from(byte & 0x7f) << (index * 7);
        if byte & 0x80 == 0 {
            return Some((number, &bytes[index + 1..]));
        }
    }
    None
}

fn av1_sequence(unit: &[u8]) -> Option<Sequence> {
    let mut bits = Bits::new(unit);
    let profile = bits.number(3)?;
    bits.skip(1);
    let (level, is_high_tier) = if bits.bit()? {
        (bits.number(5)?, false)
    } else {
        let mut delay_length = 0;
        let mut has_model = false;
        if bits.bit()? {
            bits.skip(64);
            if bits.bit()? {
                bits.golomb()?;
            }
            has_model = bits.bit()?;
            if has_model {
                delay_length = bits.number(5)? as usize + 1;
                bits.skip(42);
            }
        }
        let has_delay = bits.bit()?;
        let mut first = None;
        for _ in 0..=bits.number(5)? {
            bits.skip(12);
            let level = bits.number(5)?;
            let is_high = level > 7 && bits.bit()?;
            if has_model && bits.bit()? {
                bits.skip(delay_length * 2 + 1);
            }
            if has_delay && bits.bit()? {
                bits.skip(4);
            }
            first.get_or_insert((level, is_high));
        }
        first?
    };
    let (width_bits, height_bits) = (bits.number(4)? + 1, bits.number(4)? + 1);
    let (width, height) = (bits.number(width_bits)? + 1, bits.number(height_bits)? + 1);
    let bit_depth = av1_bit_depth(unit, bits, profile)?;
    let tier = if is_high_tier { 'H' } else { 'M' };
    Some(Sequence {
        size: PhysicalSize::new(width, height),
        bit_depth,
        profile: profile as u8,
        reordered: 0,
        name: format!("av01.{profile}.{level:02}{tier}.{bit_depth:02}"),
    })
}

/// Reads on from the size to `color_config`.
fn av1_bit_depth(unit: &[u8], mut bits: Bits<'_>, profile: u32) -> Option<u8> {
    let is_reduced = unit.first()? >> 3 & 1 == 1;
    if !is_reduced && bits.bit()? {
        bits.skip(7);
    }
    bits.skip(3);
    if !is_reduced {
        bits.skip(4);
        let has_order = bits.bit()?;
        if has_order {
            bits.skip(2);
        }
        let chooses_tools = bits.bit()?;
        let force_tools = if chooses_tools { 2 } else { bits.number(1)? };
        if force_tools > 0 && !bits.bit()? {
            bits.skip(1);
        }
        if has_order {
            bits.skip(3);
        }
    }
    bits.skip(3);
    let is_deep = bits.bit()?;
    Some(match (is_deep, profile) {
        (false, _) => 8,
        (true, 2) if bits.bit()? => 12,
        (true, _) => 10,
    })
}
