//! The headers of compressed sound, and those that AAC packets wear outside of
//! files.

use crate::{AudioCodec, AudioFormat, test_codecs::TestPacket};
use incular_platform::device::DeviceError;

/// The traits of a stream that a decoder is set up for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sound {
    pub(crate) codec: AudioCodec,
    pub(crate) sample_rate: u32,
    pub(crate) channels: u16,
    /// As [`AudioFormat::description`] has it. AAC, Opus and FLAC always have
    /// one.
    pub(crate) description: Option<Vec<u8>>,
}

const AAC_RATES: [u32; 13] = [
    96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000,
    7_350,
];

impl Sound {
    /// Finds out from the description, or else from the first packet.
    pub(crate) fn new(format: &AudioFormat, packet: &[u8]) -> Result<Self, DeviceError> {
        let codec = format.codec;
        if let Some(TestPacket { traits, .. }) = TestPacket::read(packet) {
            return Ok(Self {
                codec,
                sample_rate: traits.0,
                channels: traits.1 as u16,
                description: None,
            });
        }
        let description = format.description.as_deref();
        let read = match (codec, description) {
            (AudioCodec::Aac, Some(config)) => aac(config).map(|traits| (traits, config.to_vec())),
            (AudioCodec::Aac, None) => {
                return Adts::read(packet)
                    .map(|header| header.sound())
                    .ok_or_else(no_adts);
            }
            (AudioCodec::Opus, Some(head)) => (head.starts_with(b"OpusHead") && head.len() >= 19)
                .then(|| ((48_000, head[9].into()), head.to_vec())),
            (AudioCodec::Opus, None) => packet.first().map(|first| {
                let channels = 1 + (first >> 2 & 1);
                ((48_000, channels.into()), opus_head(channels))
            }),
            (AudioCodec::Flac, Some(start)) => flac(start).map(|traits| (traits, start.to_vec())),
            (AudioCodec::Flac, None) => {
                return Err(crate::failure("FLAC needs a description"));
            }
            (AudioCodec::Mp3, _) => mp3(packet).map(|traits| (traits, Vec::new())),
        };
        let ((sample_rate, channels), description) = read
            .filter(|((rate, channels), _)| *rate > 0 && *channels > 0)
            .ok_or_else(|| crate::failure("the headers of the sound cannot be read"))?;
        Ok(Self {
            codec,
            sample_rate,
            channels,
            description: (!description.is_empty()).then_some(description),
        })
    }

    /// The pieces of AAC in a packet without their ADTS headers, and what these
    /// say.
    pub(crate) fn without_adts(packet: &[u8]) -> Result<Vec<(Self, &[u8])>, DeviceError> {
        let mut rest = packet;
        let mut pieces = Vec::with_capacity(1);
        while !rest.is_empty() {
            let header = Adts::read(rest).ok_or_else(no_adts)?;
            pieces.push((header.sound(), &rest[header.header..header.length]));
            rest = &rest[header.length..];
        }
        Ok(pieces)
    }
}

fn no_adts() -> DeviceError {
    crate::failure("the AAC has neither a description nor ADTS headers")
}

/// The start of an `AudioSpecificConfig`.
fn aac(config: &[u8]) -> Option<(u32, u16)> {
    let &[first, second, ..] = config else {
        return None;
    };
    let index = (first & 7) << 1 | second >> 7;
    // 15 is followed by the rate itself.
    if index == 15 {
        let bytes: [u8; 5] = config.get(..5)?.try_into().ok()?;
        let [_, second, third, fourth, fifth] = bytes.map(u32::from);
        let rate = (second & 0x7f) << 17 | third << 9 | fourth << 1 | fifth >> 7;
        return Some((rate, aac_channels((fifth >> 3 & 0xf) as u8)));
    }
    let rate = *AAC_RATES.get(usize::from(index))?;
    Some((rate, aac_channels(second >> 3 & 0xf)))
}

const fn aac_channels(configuration: u8) -> u16 {
    match configuration {
        7 => 8,
        // 0 describes them elsewhere, which nearly always means two.
        0 => 2,
        few => few as u16,
    }
}

/// An `AudioSpecificConfig` of two bytes.
const fn aac_config(kind: u8, rate: u8, channels: u8) -> [u8; 2] {
    [kind << 3 | rate >> 1, rate << 7 | channels << 3]
}

/// The header of an AAC packet that travels alone.
struct Adts {
    /// The audio object type; 2 is AAC-LC.
    kind: u8,
    /// The index in [`AAC_RATES`].
    rate: u8,
    channels: u8,
    /// Of the header itself, and with the sound.
    header: usize,
    length: usize,
}

impl Adts {
    fn read(packet: &[u8]) -> Option<Self> {
        let &[0xff, second, third, fourth, fifth, sixth, _, ..] = packet else {
            return None;
        };
        if second & 0xf6 != 0xf0 {
            return None;
        }
        let read = Self {
            kind: (third >> 6) + 1,
            rate: third >> 2 & 0xf,
            channels: (third & 1) << 2 | fourth >> 6,
            // It has a checksum if a bit is not set.
            header: if second & 1 == 1 { 7 } else { 9 },
            length: usize::from(fourth & 3) << 11
                | usize::from(fifth) << 3
                | usize::from(sixth >> 5),
        };
        let is_valid = usize::from(read.rate) < AAC_RATES.len()
            && (read.header..=packet.len()).contains(&read.length);
        is_valid.then_some(read)
    }

    fn sound(&self) -> Sound {
        Sound {
            codec: AudioCodec::Aac,
            sample_rate: AAC_RATES[usize::from(self.rate)],
            channels: aac_channels(self.channels),
            description: Some(aac_config(self.kind, self.rate, self.channels).to_vec()),
        }
    }
}

/// AAC-LC with an ADTS header in front. `None` if the header has no place for
/// the rate, the channels or the length.
pub(crate) fn with_adts(sound: &[u8], sample_rate: u32, channels: u16) -> Option<Vec<u8>> {
    let rate = AAC_RATES.iter().position(|rate| *rate == sample_rate)? as u8;
    let channels = match channels {
        1..=6 => channels as u8,
        8 => 7,
        _ => return None,
    };
    let length = sound.len() + 7;
    if length >= 1 << 13 {
        return None;
    }
    let mut packet = Vec::with_capacity(length);
    packet.extend_from_slice(&[
        0xff,
        0xf1,
        1 << 6 | rate << 2 | channels >> 2,
        channels << 6 | (length >> 11) as u8,
        (length >> 3) as u8,
        (length << 5) as u8 | 0x1f,
        0xfc,
    ]);
    packet.extend_from_slice(sound);
    Some(packet)
}

/// RFC 7845, section 5.1, for one or two channels.
pub(crate) fn opus_head(channels: u8) -> Vec<u8> {
    let mut head = b"OpusHead\x01".to_vec();
    head.push(channels);
    // Nothing to skip at the start, a rate of 48000, no gain, and the plain
    // order of the channels.
    head.extend_from_slice(&[0, 0, 0x80, 0xbb, 0, 0, 0, 0, 0]);
    head
}

/// The `STREAMINFO` after `fLaC`.
fn flac(start: &[u8]) -> Option<(u32, u16)> {
    let info = start.strip_prefix(b"fLaC")?.get(4..)?;
    let &[high, middle, low] = info.get(10..13)? else {
        return None;
    };
    let rate = u32::from(high) << 12 | u32::from(middle) << 4 | u32::from(low) >> 4;
    Some((rate, u16::from(low >> 1 & 7) + 1))
}

/// The header of an MPEG audio frame.
fn mp3(packet: &[u8]) -> Option<(u32, u16)> {
    let &[0xff, second, third, fourth, ..] = packet else {
        return None;
    };
    // Where MPEG has no layer it is the ADTS header of AAC.
    if second & 0xe0 != 0xe0 || second & 0b110 == 0 {
        return None;
    }
    let rate = *[44_100, 48_000, 32_000].get(usize::from(third >> 2 & 3))?;
    let rate = match second >> 3 & 3 {
        0 => rate / 4,
        2 => rate / 2,
        3 => rate,
        _ => return None,
    };
    Some((rate, if fourth >> 6 == 3 { 1 } else { 2 }))
}
