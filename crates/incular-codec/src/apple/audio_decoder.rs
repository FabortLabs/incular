//! Sound from packets.

use super::converter::{Converter, Feed, after, described_by, packet_format, samples_format};
use crate::{AudioBuffer, AudioCodec, Packet, port::Outlet, sound::Sound, worker::Work};
use incular_platform::device::DeviceError;
use objc2_audio_toolbox::{
    kAudioConverterDecompressionMagicCookie, kAudioConverterOutputChannelLayout,
};
use objc2_core_audio_types::{
    AudioChannelLayoutTag, AudioStreamBasicDescription, kAudioChannelLayoutTag_MPEG_3_0_A,
    kAudioChannelLayoutTag_MPEG_4_0_A, kAudioChannelLayoutTag_MPEG_5_0_A,
    kAudioChannelLayoutTag_MPEG_5_1_A, kAudioChannelLayoutTag_MPEG_7_1_A,
};
use std::time::Duration;

/// How many samples of each channel come out at a time at most.
const PIECE: u32 = 4096;

/// How far timestamps may be off what the sound lasted before they count as a
/// gap. Files round them, and codecs hold a packet or two back.
const JUMP: Duration = Duration::from_millis(200);

/// Counts on from a timestamp, because pieces do not end where packets do.
struct Clock {
    start: Duration,
    samples: u64,
    /// Of the last packet. Several may come from one of the app's.
    latest: Duration,
}

impl Clock {
    fn follow(&mut self, timestamp: Duration, sample_rate: u32) {
        if timestamp == self.latest {
            return;
        }
        self.latest = timestamp;
        let now = after(self.start, self.samples, sample_rate);
        if now.abs_diff(timestamp) > JUMP {
            self.start = timestamp;
            self.samples = 0;
        }
    }
}

pub(super) struct SoundDecoder {
    sound: Sound,
    outlet: Outlet<AudioBuffer>,
    coder: Coder,
    clock: Option<Clock>,
}

/// A converter for packets of one length.
struct Coder {
    converter: Converter,
    packet_length: u32,
    sample_rate: u32,
    channels: u16,
    room: Vec<f32>,
}

impl Coder {
    fn new(sound: &Sound, packet_length: u32) -> Result<Self, DeviceError> {
        let guess = packet_format(
            sound.codec,
            sound.sample_rate,
            sound.channels,
            packet_length,
        );
        let (format, cookie) = with_headers(sound, guess);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "sample rates are whole and small"
        )]
        let sample_rate = format.mSampleRate as u32;
        let channels = format.mChannelsPerFrame;
        let converter = Converter::new(format, samples_format(format.mSampleRate, channels))?;
        // What cannot be decoded without it fails at the first packet.
        converter.set(kAudioConverterDecompressionMagicCookie, &cookie);
        if let Some(layout) = layout(channels) {
            // The tag, no bitmap and no list. Without it the channels stay as
            // the codec has them.
            converter.set(kAudioConverterOutputChannelLayout, &[layout, 0, 0]);
        }
        Ok(Self {
            converter,
            packet_length,
            sample_rate,
            channels: channels as u16,
            room: vec![0.; (PIECE * channels) as usize],
        })
    }

    fn decode(
        &mut self,
        packet: Option<&[u8]>,
        clock: &mut Clock,
        outlet: &Outlet<AudioBuffer>,
    ) -> Result<(), DeviceError> {
        let feed = Feed {
            bytes: packet.unwrap_or_default(),
            packets: packet.is_some().into(),
            is_last: packet.is_none(),
        };
        let (sample_rate, channels) = (self.sample_rate, self.channels);
        self.converter.run(feed, &mut self.room, PIECE, |samples| {
            let timestamp = after(clock.start, clock.samples, sample_rate);
            clock.samples += samples.len() as u64 / u64::from(channels);
            if let Some(buffer) = AudioBuffer::new(samples, sample_rate, channels) {
                outlet.send(buffer.with_timestamp(timestamp));
            }
        })
    }
}

/// The order of channels that WAV files have: left, right, center, bass, and
/// then those at the sides and behind.
fn layout(channels: u32) -> Option<AudioChannelLayoutTag> {
    match channels {
        3 => Some(kAudioChannelLayoutTag_MPEG_3_0_A),
        4 => Some(kAudioChannelLayoutTag_MPEG_4_0_A),
        5 => Some(kAudioChannelLayoutTag_MPEG_5_0_A),
        6 => Some(kAudioChannelLayoutTag_MPEG_5_1_A),
        8 => Some(kAudioChannelLayoutTag_MPEG_7_1_A),
        _ => None,
    }
}

/// The samples of each channel in a packet, as far as they are known before
/// the first.
fn usual_length(sound: &Sound) -> u32 {
    match sound.codec {
        AudioCodec::Aac => 1024,
        AudioCodec::Opus => 960,
        AudioCodec::Mp3 if sound.sample_rate < 32_000 => 576,
        AudioCodec::Mp3 => 1152,
        // The largest block, the third and fourth byte of the `STREAMINFO`.
        AudioCodec::Flac => match stream_info(sound) {
            Some([_, _, high, low, ..]) => u16::from_be_bytes([*high, *low]).into(),
            None => 4096,
        },
    }
}

/// The samples of each channel in an Opus packet, RFC 6716, section 3.1.
fn opus_length(packet: &[u8]) -> Option<u32> {
    let first = *packet.first()?;
    let kind = usize::from(first >> 3);
    let length = match kind {
        0..12 => [480, 960, 1920, 2880][kind & 3],
        12..16 => [480, 960][kind & 1],
        _ => [120, 240, 480, 960][kind & 3],
    };
    let count = match first & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => u32::from(packet.get(1)? & 0x3f),
    };
    (count > 0).then_some(length * count)
}

/// The format that the headers name, and the headers as Apple wants them.
fn with_headers(
    sound: &Sound,
    mut guess: AudioStreamBasicDescription,
) -> (AudioStreamBasicDescription, Vec<u8>) {
    let headers = sound.description.as_deref().unwrap_or_default();
    let cookie = match sound.codec {
        AudioCodec::Aac => aac_cookie(headers),
        AudioCodec::Flac => {
            if let Some(info) = stream_info(sound) {
                guess.mFormatFlags = depth_flag((info[12] & 1) << 4 | info[13] >> 4);
                flac_cookie(info)
            } else {
                Vec::new()
            }
        }
        // It says where the channels are. One or two need no words.
        AudioCodec::Opus if sound.channels > 2 => headers.to_vec(),
        AudioCodec::Opus | AudioCodec::Mp3 => return (guess, Vec::new()),
    };
    (described_by(&cookie, guess), cookie)
}

/// An `ES_Descriptor`, ISO/IEC 14496-1, section 7.2.6.5, around the
/// `AudioSpecificConfig`.
fn aac_cookie(config: &[u8]) -> Vec<u8> {
    let part = |tag: u8, content: &[u8]| {
        let length = content.len();
        let digit = |place: usize| (length >> (7 * place) & 0x7f) as u8;
        let mut part = vec![
            tag,
            digit(3) | 0x80,
            digit(2) | 0x80,
            digit(1) | 0x80,
            digit(0),
        ];
        part.extend_from_slice(content);
        part
    };
    // MPEG-4 audio, a stream of sound, and nothing said of buffers and bits.
    let mut decoder = vec![0x40, 0x15];
    decoder.extend_from_slice(&[0; 11]);
    decoder.extend_from_slice(&part(5, config));
    // The stream has no number and no flags.
    let mut stream = vec![0; 3];
    stream.extend_from_slice(&part(4, &decoder));
    part(3, &stream)
}

/// The block after `fLaC` and its own header.
fn stream_info(sound: &Sound) -> Option<&[u8; 34]> {
    let start = sound.description.as_deref()?.strip_prefix(b"fLaC")?;
    start.get(4..)?.first_chunk()
}

/// The `dfLa` box of an MP4 file, with the `STREAMINFO` as the only block.
fn flac_cookie(info: &[u8; 34]) -> Vec<u8> {
    let mut cookie = vec![0, 0, 0, 50];
    cookie.extend_from_slice(b"dfLa");
    cookie.extend_from_slice(&[0, 0, 0, 0]);
    // The last block, of kind 0.
    cookie.extend_from_slice(&[0x80, 0, 0, 34]);
    cookie.extend_from_slice(info);
    cookie
}

/// `kAppleLosslessFormatFlag_16BitSourceData` and its siblings, which FLAC
/// shares.
const fn depth_flag(depth_less_one: u8) -> u32 {
    match depth_less_one {
        0..16 => 1,
        16..20 => 2,
        20..24 => 3,
        _ => 4,
    }
}

impl SoundDecoder {
    pub(super) fn open(sound: Sound, outlet: Outlet<AudioBuffer>) -> Result<Self, DeviceError> {
        Ok(Self {
            coder: Coder::new(&sound, usual_length(&sound))?,
            sound,
            outlet,
            clock: None,
        })
    }
}

impl Work<Packet> for SoundDecoder {
    fn push(&mut self, packet: Packet) -> Result<(), DeviceError> {
        let data = packet.data();
        if data.is_empty() {
            return Ok(());
        }
        // Apple's decoder takes Opus packets of one length only.
        if self.sound.codec == AudioCodec::Opus
            && let Some(length) = opus_length(data)
            && length != self.coder.packet_length
        {
            self.finish()?;
            self.coder = Coder::new(&self.sound, length)?;
        }
        let clock = self.clock.get_or_insert(Clock {
            start: packet.timestamp(),
            samples: 0,
            latest: packet.timestamp(),
        });
        clock.follow(packet.timestamp(), self.coder.sample_rate);
        self.coder.decode(Some(data), clock, &self.outlet)
    }

    fn finish(&mut self) -> Result<(), DeviceError> {
        match &mut self.clock {
            Some(clock) => self.coder.decode(None, clock, &self.outlet),
            // Nothing went in.
            None => Ok(()),
        }
    }
}
