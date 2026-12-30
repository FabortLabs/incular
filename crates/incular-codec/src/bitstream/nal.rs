//! The units of H.264 and H.265, which follow a start code (Annex B) or their
//! own length (`avcC` and `hvcC`).

use crate::{VideoCodec, VideoFormat};
use incular_platform::device::DeviceError;

/// The units of an Annex B packet, without their start codes.
pub(crate) fn units(packet: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = &packet[start_code(packet).map_or(packet.len(), |start| start + 3)..];
    std::iter::from_fn(move || {
        while !rest.is_empty() {
            let end = start_code(rest).unwrap_or(rest.len());
            let unit = &rest[..end];
            rest = rest.get(end + 3..).unwrap_or_default();
            // The zero in front of a long start code, or padding.
            let length = unit.iter().rposition(|byte| *byte != 0);
            if let Some(last) = length {
                return Some(&unit[..=last]);
            }
        }
        None
    })
}

fn start_code(bytes: &[u8]) -> Option<usize> {
    let mut place = 0;
    while let Some(window) = bytes.get(place..place + 3) {
        match window {
            [0, 0, 1] => return Some(place),
            // Only a zero can be in a start code before its end.
            [_, _, 2..=u8::MAX] => place += 3,
            _ => place += 1,
        }
    }
    None
}

fn kind(codec: VideoCodec, unit: &[u8]) -> u8 {
    let first = unit.first().copied().unwrap_or(0);
    if codec == VideoCodec::H265 {
        first >> 1 & 0x3f
    } else {
        first & 0x1f
    }
}

/// Whether the unit is a header for many pictures: SPS, PPS or VPS.
#[allow(dead_code, reason = "only some systems need it")]
pub(crate) fn is_parameter_set(codec: VideoCodec, unit: &[u8]) -> bool {
    match codec {
        VideoCodec::H265 => matches!(kind(codec, unit), 32..=34),
        _ => matches!(kind(codec, unit), 7 | 8),
    }
}

pub(super) fn is_sequence_header(codec: VideoCodec, unit: &[u8]) -> bool {
    kind(codec, unit) == if codec == VideoCodec::H265 { 33 } else { 7 }
}

/// Whether decoding can start with the picture of this unit.
pub(super) fn is_key(codec: VideoCodec, unit: &[u8]) -> bool {
    match codec {
        VideoCodec::H265 => matches!(kind(codec, unit), 16..=21),
        _ => kind(codec, unit) == 5,
    }
}

/// What an Annex B packet has of the headers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Headers {
    /// Nothing else. Some senders give them a packet of their own.
    Only,
    /// It has a key frame without them.
    Missing,
    /// It has them, or needs none.
    Fine,
}

pub(crate) fn headers(codec: VideoCodec, packet: &[u8]) -> Headers {
    if !matches!(codec, VideoCodec::H264 | VideoCodec::H265) {
        return Headers::Fine;
    }
    let mut has_headers = false;
    for unit in units(packet) {
        has_headers |= is_parameter_set(codec, unit);
        let is_picture = match codec {
            VideoCodec::H265 => kind(codec, unit) < 32,
            _ => matches!(kind(codec, unit), 1..=5),
        };
        // The headers of a picture come before it.
        if is_picture {
            return if is_key(codec, unit) && !has_headers {
                Headers::Missing
            } else {
                Headers::Fine
            };
        }
    }
    if has_headers {
        Headers::Only
    } else {
        Headers::Fine
    }
}

/// Brings packets into the one form that the decoders get: Annex B, with the
/// headers in front of each key frame. Codecs other than H.264 and H.265 pass
/// through.
pub(crate) struct Unpacker {
    codec: VideoCodec,
    /// From the description: the bytes of a length, and the headers in Annex B.
    packed: Option<(usize, Vec<u8>)>,
}

const INVALID: &str = "the description is not that of an H.264 or H.265 track";

impl Unpacker {
    pub(crate) fn new(format: &VideoFormat) -> Result<Self, DeviceError> {
        let codec = format.codec;
        let packed = match (&format.description, codec) {
            (Some(description), VideoCodec::H264 | VideoCodec::H265) => {
                let read = if codec == VideoCodec::H264 {
                    avc(description)
                } else {
                    hevc(description)
                };
                Some(read.ok_or_else(|| crate::failure(INVALID))?)
            }
            _ => None,
        };
        Ok(Self { codec, packed })
    }

    /// `None` leaves the packet as it is.
    pub(crate) fn unpack(&self, packet: &[u8]) -> Result<Option<Vec<u8>>, DeviceError> {
        let Some((length_size, headers)) = &self.packed else {
            return Ok(None);
        };
        let mut unpacked = Vec::with_capacity(headers.len() + packet.len() + 16);
        let (mut rest, mut is_key, mut has_headers) = (packet, false, false);
        while !rest.is_empty() {
            let unit = split(&mut rest, *length_size)
                .ok_or_else(|| crate::failure("a packet ends within a unit"))?;
            is_key |= self::is_key(self.codec, unit);
            has_headers |= is_sequence_header(self.codec, unit);
            append(&mut unpacked, unit);
        }
        if is_key && !has_headers {
            unpacked.splice(0..0, headers.iter().copied());
        }
        Ok(Some(unpacked))
    }
}

fn append(packet: &mut Vec<u8>, unit: &[u8]) {
    packet.extend_from_slice(&[0, 0, 0, 1]);
    packet.extend_from_slice(unit);
}

/// Takes what follows a big-endian length of `size` bytes.
fn split<'a>(bytes: &mut &'a [u8], size: usize) -> Option<&'a [u8]> {
    let (length, rest) = bytes.split_at_checked(size)?;
    let length = length
        .iter()
        .fold(0_usize, |length, byte| length << 8 | usize::from(*byte));
    let (unit, rest) = rest.split_at_checked(length)?;
    *bytes = rest;
    Some(unit)
}

/// `AVCDecoderConfigurationRecord`.
fn avc(description: &[u8]) -> Option<(usize, Vec<u8>)> {
    let [1, _, _, _, lengths, sequences, rest @ ..] = description else {
        return None;
    };
    let mut rest = rest;
    let mut headers = Vec::new();
    for _ in 0..sequences & 0x1f {
        append(&mut headers, split(&mut rest, 2)?);
    }
    let (pictures, mut rest) = rest.split_first()?;
    for _ in 0..*pictures {
        append(&mut headers, split(&mut rest, 2)?);
    }
    Some((usize::from(lengths & 3) + 1, headers))
}

/// `HEVCDecoderConfigurationRecord`.
fn hevc(description: &[u8]) -> Option<(usize, Vec<u8>)> {
    if description.first() != Some(&1) {
        return None;
    }
    let lengths = description.get(21)?;
    let mut rest = description.get(23..)?;
    let mut headers = Vec::new();
    for _ in 0..description[22] {
        let ([_kind, high, low], units) = rest.split_first_chunk()?;
        rest = units;
        for _ in 0..u16::from_be_bytes([*high, *low]) {
            append(&mut headers, split(&mut rest, 2)?);
        }
    }
    Some((usize::from(lengths & 3) + 1, headers))
}
