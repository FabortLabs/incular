//! What VideoToolbox wants to know of a video before it decodes it, and
//! packets in the form in which it takes them.

use super::{NO_TIME, check, created, to_time};
use crate::{
    Packet, VideoCodec,
    bitstream::{Sequence, is_parameter_set, units},
};
use incular_platform::device::DeviceError;
use objc2_core_foundation::{CFBoolean, CFData, CFDictionary, CFRetained, CFString, CFType};
use objc2_core_media::{
    CMBlockBuffer, CMFormatDescription, CMSampleBuffer, CMSampleTimingInfo, CMVideoCodecType,
    CMVideoFormatDescriptionCreate, CMVideoFormatDescriptionCreateFromH264ParameterSets,
    CMVideoFormatDescriptionCreateFromHEVCParameterSets, kCMBlockBufferAssureMemoryNowFlag,
    kCMFormatDescriptionExtension_FullRangeVideo,
    kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms,
    kCMFormatDescriptionExtension_YCbCrMatrix, kCMVideoCodecType_AV1, kCMVideoCodecType_VP9,
};
use objc2_core_video::{
    kCVImageBufferYCbCrMatrix_ITU_R_601_4, kCVImageBufferYCbCrMatrix_ITU_R_709_2,
    kCVImageBufferYCbCrMatrix_ITU_R_2020,
};
use std::ptr::{NonNull, null, null_mut};

pub(super) type Format = CFRetained<CMFormatDescription>;

/// The headers of a key frame, each once.
pub(super) fn parameter_sets(codec: VideoCodec, packet: &[u8]) -> Vec<&[u8]> {
    let mut sets = Vec::new();
    if matches!(codec, VideoCodec::H264 | VideoCodec::H265) {
        for unit in units(packet) {
            if is_parameter_set(codec, unit) && !sets.contains(&unit) {
                sets.push(unit);
            }
        }
    }
    sets
}

/// `key` is the packet of a key frame.
pub(super) fn format(
    codec: VideoCodec,
    sequence: &Sequence,
    key: &[u8],
) -> Result<Format, DeviceError> {
    match codec {
        VideoCodec::H264 | VideoCodec::H265 => from_sets(codec, &parameter_sets(codec, key)),
        VideoCodec::Vp8 => Err(DeviceError::Unsupported),
        VideoCodec::Vp9 => vp9(sequence, key),
        VideoCodec::Av1 => av1(sequence, key),
    }
}

fn from_sets(codec: VideoCodec, sets: &[&[u8]]) -> Result<Format, DeviceError> {
    let starts: Vec<NonNull<u8>> = sets.iter().map(|set| NonNull::from(*set).cast()).collect();
    let lengths: Vec<usize> = sets.iter().map(|set| set.len()).collect();
    let (Some(first), Some(first_length)) = (starts.first(), lengths.first()) else {
        return Err(crate::failure("a key frame has no headers"));
    };
    let mut format = null();
    // SAFETY: both lists are as long as is said and live through the call,
    // which copies them. 4 bytes hold a unit's length, as `sample` writes it.
    unsafe {
        let status = if codec == VideoCodec::H264 {
            CMVideoFormatDescriptionCreateFromH264ParameterSets(
                None,
                sets.len(),
                NonNull::from(first),
                NonNull::from(first_length),
                4,
                NonNull::from(&mut format),
            )
        } else {
            CMVideoFormatDescriptionCreateFromHEVCParameterSets(
                None,
                sets.len(),
                NonNull::from(first),
                NonNull::from(first_length),
                4,
                None,
                NonNull::from(&mut format),
            )
        };
        created(status, format.cast_mut(), "the video's headers are damaged")
    }
}

/// With the box that an MP4 file has for the codec.
fn from_box(
    codec: CMVideoCodecType,
    sequence: &Sequence,
    name: &'static str,
    content: &[u8],
    colors: &[(&CFString, &CFType)],
) -> Result<Format, DeviceError> {
    let atoms = CFDictionary::<CFString, CFType>::from_slices(
        &[&*CFString::from_static_str(name)],
        &[CFData::from_bytes(content).as_ref()],
    );
    // SAFETY: a constant of Core Media.
    let atoms_key = unsafe { kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms };
    let atoms: &CFType = atoms.as_ref();
    let (keys, values): (Vec<_>, Vec<_>) =
        [(atoms_key, atoms)].iter().chain(colors).copied().unzip();
    let extensions = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
    let side = |length: u32| i32::try_from(length).unwrap_or(i32::MAX);
    let mut format = null();
    // SAFETY: the extensions have the types that Core Media names.
    unsafe {
        let status = CMVideoFormatDescriptionCreate(
            None,
            codec,
            side(sequence.size.width),
            side(sequence.size.height),
            Some(extensions.as_opaque()),
            NonNull::from(&mut format),
        );
        created(status, format.cast_mut(), "the video cannot be described")
    }
}

/// A `vpcC` box, whose format the WebM project defines.
fn vp9(sequence: &Sequence, key: &[u8]) -> Result<Format, DeviceError> {
    // The odd ones have more colors than any decoder of Apple.
    if sequence.profile & 1 == 1 {
        return Err(DeviceError::Unsupported);
    }
    // After the start of the header and its mark. Profile 2 says first how
    // many bits a sample has.
    let colors = key.get(4).copied().unwrap_or(0) << (sequence.profile / 2);
    let (space, is_full) = (colors >> 5, colors >> 4 & 1 == 1);
    // SAFETY: constants of Core Video.
    let (code, matrix) = unsafe {
        match space {
            1 | 3 => (6, kCVImageBufferYCbCrMatrix_ITU_R_601_4),
            5 => (9, kCVImageBufferYCbCrMatrix_ITU_R_2020),
            _ => (1, kCVImageBufferYCbCrMatrix_ITU_R_709_2),
        }
    };
    let level = sequence.name.split('.').nth(2);
    let level = level.and_then(|level| level.parse().ok()).unwrap_or(61);
    let transfer = if code == 9 { 14 } else { code };
    let content = [
        // The version, and no flags.
        1,
        0,
        0,
        0,
        sequence.profile,
        level,
        // 1 is half the colors on both sides.
        sequence.bit_depth << 4 | 1 << 1 | u8::from(is_full),
        code,
        transfer,
        code,
        // Nothing follows.
        0,
        0,
    ];
    // SAFETY: constants of Core Media.
    let colors: [(&CFString, &CFType); 2] = unsafe {
        [
            (kCMFormatDescriptionExtension_YCbCrMatrix, matrix.as_ref()),
            (
                kCMFormatDescriptionExtension_FullRangeVideo,
                CFBoolean::new(is_full).as_ref(),
            ),
        ]
    };
    from_box(kCMVideoCodecType_VP9, sequence, "vpcC", &content, &colors)
}

/// An `av1C` box: a summary of the sequence header, and the header itself.
fn av1(sequence: &Sequence, key: &[u8]) -> Result<Format, DeviceError> {
    // Only the main profile, with half the colors on both sides.
    if sequence.profile != 0 {
        return Err(DeviceError::Unsupported);
    }
    let header =
        av1_sequence_header(key).ok_or_else(|| crate::failure("a key frame has no header"))?;
    // Such as "08M", or "16H" for the high tier.
    let level = sequence.name.split('.').nth(2).unwrap_or_default();
    let (level, tier) = level.split_at_checked(2).unwrap_or(("31", ""));
    let mut content = vec![
        // The version and a mark.
        0x81,
        level.parse().unwrap_or(31),
        u8::from(tier == "H") << 7 | u8::from(sequence.bit_depth > 8) << 6 | 0b1100,
        0,
    ];
    content.extend_from_slice(header);
    from_box(kCMVideoCodecType_AV1, sequence, "av1C", &content, &[])
}

/// The first unit that describes the sequence, with its own header.
fn av1_sequence_header(packet: &[u8]) -> Option<&[u8]> {
    const SEQUENCE_HEADER: u8 = 1;
    let mut rest = packet;
    loop {
        let header = *rest.first()?;
        // The last unit may have no length.
        if header & 2 == 0 {
            return None;
        }
        let start = 1 + usize::from(header >> 2 & 1);
        let digits = rest.get(start..)?;
        let count = 1 + digits.iter().take(8).position(|digit| digit & 0x80 == 0)?;
        let length = digits[..count]
            .iter()
            .rev()
            .fold(0, |length, digit| length << 7 | usize::from(digit & 0x7f));
        let (unit, after) = rest.split_at_checked((start + count).checked_add(length)?)?;
        if header >> 3 & 0xf == SEQUENCE_HEADER {
            return Some(unit);
        }
        rest = after;
    }
}

/// Whether the samples of the video use the whole range of numbers.
pub(super) fn is_full_range(format: &CMFormatDescription) -> bool {
    // SAFETY: a constant of Core Media, and a plain query.
    let extension = unsafe { format.extension(kCMFormatDescriptionExtension_FullRangeVideo) };
    extension.is_some_and(|is_full| {
        is_full
            .downcast_ref::<CFBoolean>()
            .is_some_and(CFBoolean::as_bool)
    })
}

/// The content of a packet as MP4 files have it. Empty if there is no picture.
fn packed<'a>(codec: VideoCodec, packet: &'a [u8], format_sets: &[Vec<u8>]) -> Vec<u8> {
    match codec {
        VideoCodec::H264 | VideoCodec::H265 => {
            let mut data = Vec::with_capacity(packet.len() + 16);
            // The headers are in the format already.
            let is_new = |unit: &&'a [u8]| {
                !is_parameter_set(codec, unit) || !format_sets.iter().any(|set| set == unit)
            };
            for unit in units(packet).filter(is_new) {
                data.extend_from_slice(&(unit.len() as u32).to_be_bytes());
                data.extend_from_slice(unit);
            }
            data
        }
        // MP4 files leave out the unit that only separates pictures.
        VideoCodec::Av1 => packet.strip_prefix(&[0x12, 0]).unwrap_or(packet).to_vec(),
        VideoCodec::Vp8 | VideoCodec::Vp9 => packet.to_vec(),
    }
}

/// `None` if the packet has no picture. `format_sets` are the headers that
/// `format` was made of.
pub(super) fn sample(
    codec: VideoCodec,
    packet: &Packet,
    format: &CMFormatDescription,
    format_sets: &[Vec<u8>],
) -> Result<Option<CFRetained<CMSampleBuffer>>, DeviceError> {
    let data = packed(codec, packet.data(), format_sets);
    if data.is_empty() {
        return Ok(None);
    }
    let length = data.len();
    let timing = CMSampleTimingInfo {
        duration: NO_TIME,
        presentationTimeStamp: to_time(packet.timestamp()),
        decodeTimeStamp: NO_TIME,
    };
    let (mut block, mut sample) = (null_mut(), null_mut());
    // SAFETY: Core Media makes the memory for the block, as long as `data`,
    // which is copied there. One sample fills it, with one time and one length.
    unsafe {
        let status = CMBlockBuffer::create_with_memory_block(
            None,
            null_mut(),
            length,
            None,
            null(),
            0,
            length,
            kCMBlockBufferAssureMemoryNowFlag,
            NonNull::from(&mut block),
        );
        let block = created(status, block, "no memory for a packet")?;
        let bytes = NonNull::from(&data[..]).cast();
        let status = CMBlockBuffer::replace_data_bytes(bytes, &block, 0, length);
        check(status, "a packet cannot be copied")?;
        let status = CMSampleBuffer::create_ready(
            None,
            Some(&block),
            Some(format),
            1,
            1,
            &raw const timing,
            1,
            &raw const length,
            NonNull::from(&mut sample),
        );
        created(status, sample, "a packet cannot be wrapped").map(Some)
    }
}
