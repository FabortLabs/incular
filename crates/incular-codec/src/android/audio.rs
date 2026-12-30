//! Sound, which goes through memory on both sides.

use super::{
    codec::{Direction, Filled, MediaCodec, Output},
    mime, number,
    runner::{Collect, Runner, Travelers},
    start,
    video::write,
};
use crate::{
    AudioBuffer, AudioCodec, Packet, audio::EncodedAudio, port::Outlet, sound::Sound, worker::Work,
};
use incular_platform::device::DeviceError;
use ndk::media::media_format::MediaFormat;
use std::time::Duration;

/// `AudioFormat.ENCODING_PCM_*`. Without one it is 16 bits.
const PCM_16: i32 = 2;
const PCM_8: i32 = 3;
const PCM_FLOAT: i32 = 4;
const PCM_24: i32 = 21;
const PCM_32: i32 = 22;

fn format(codec: AudioCodec, sample_rate: u32, channels: u16) -> MediaFormat {
    let mut format = MediaFormat::new();
    format.set_str("mime", mime(codec.into()));
    format.set_i32("sample-rate", number(sample_rate));
    format.set_i32("channel-count", channels.into());
    format
}

/// How long `count` moments of sound last.
fn length(count: u64, sample_rate: u32) -> Duration {
    let nanos = u128::from(count) * 1_000_000_000 / u128::from(sample_rate.max(1));
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

pub(super) fn decode(sound: &Sound, outlet: Outlet<AudioBuffer>) -> Result<Decoder, DeviceError> {
    let mut format = format(sound.codec, sound.sample_rate, sound.channels);
    let description = sound.description.as_deref().unwrap_or_default();
    let largest = match sound.codec {
        // Its packets may be larger than the sound itself.
        AudioCodec::Flac => 1 << 19,
        AudioCodec::Aac | AudioCodec::Opus | AudioCodec::Mp3 => 1 << 16,
    };
    format.set_i32("max-input-size", largest);
    match sound.codec {
        AudioCodec::Aac => format.set_buffer("csd-0", description),
        AudioCodec::Opus => {
            format.set_buffer("csd-0", description);
            // Both in nanoseconds: what to skip at the start, as the header has
            // it, and the usual run-up after a jump.
            let skipped = match description.get(10..12) {
                Some(&[low, high]) => u16::from_le_bytes([low, high]),
                _ => 0,
            };
            let skipped = length(skipped.into(), 48_000).as_nanos() as u64;
            format.set_buffer("csd-1", &skipped.to_ne_bytes());
            format.set_buffer("csd-2", &80_000_000_u64.to_ne_bytes());
        }
        AudioCodec::Flac => {
            let info = stream_info(description)
                .ok_or_else(|| crate::failure("the headers of the FLAC are incomplete"))?;
            format.set_buffer("csd-0", &info);
            // The decoder would cut the samples to 16 bits.
            if bits(&info) > 16 {
                format.set_i32("pcm-encoding", PCM_FLOAT);
            }
        }
        AudioCodec::Mp3 => {}
    }
    let codec = start(sound.codec.into(), Direction::Decode, &format, None)?;
    let buffers = Buffers {
        outlet,
        sample_rate: sound.sample_rate,
        channels: sound.channels,
        encoding: PCM_16,
        travelers: Travelers::new(),
        next: None,
    };
    Ok(Decoder(Runner::new(codec, buffers)))
}

/// `fLaC` and the `STREAMINFO`, marked as the last block. Pictures and tags may
/// follow in a file, and be large.
fn stream_info(start: &[u8]) -> Option<[u8; 42]> {
    let mut info: [u8; 42] = start.get(..42)?.try_into().ok()?;
    info[4] |= 0x80;
    Some(info)
}

const fn bits(info: &[u8; 42]) -> u8 {
    ((info[20] & 1) << 4 | info[21] >> 4) + 1
}

pub(super) struct Decoder(Runner<Buffers>);

impl Work<Packet> for Decoder {
    fn push(&mut self, packet: Packet) -> Result<(), DeviceError> {
        self.0.feed(|buffers, _codec, buffer| {
            let size = write(packet.data(), buffer)?;
            let time = buffers.travelers.add(packet.timestamp(), ());
            Ok(Filled { size, time })
        })
    }

    fn finish(&mut self) -> Result<(), DeviceError> {
        self.0.finish()
    }

    fn poll(&mut self) -> Result<Option<Duration>, DeviceError> {
        self.0.poll()
    }
}

/// Hands out what a decoder gives.
struct Buffers {
    outlet: Outlet<AudioBuffer>,
    sample_rate: u32,
    channels: u16,
    encoding: i32,
    travelers: Travelers<()>,
    /// When the last buffer ended.
    next: Option<Duration>,
}

impl Collect for Buffers {
    fn collect(&mut self, output: Output<'_>) -> Result<(), DeviceError> {
        let micros = output.time();
        let told = self
            .travelers
            .take(micros)
            .map_or(Duration::from_micros(micros), |(time, ())| time);
        let mut samples = samples(output.data()?, self.encoding)?;
        samples.truncate(samples.len() - samples.len() % usize::from(self.channels));
        if samples.is_empty() {
            return Ok(());
        }
        let Some(buffer) = AudioBuffer::new(samples, self.sample_rate, self.channels) else {
            return Err(crate::failure("the decoder gave no sound"));
        };
        let time = self
            .next
            .filter(|next| is_same(*next, told))
            .unwrap_or(told);
        self.next = Some(time + buffer.duration());
        self.outlet.send(buffer.with_timestamp(time));
        Ok(())
    }

    fn format_changed(&mut self, codec: &MediaCodec) {
        let Some(format) = codec.output_format() else {
            return;
        };
        // A part of the stream may double the rate or the channels of AAC.
        let positive = |name| format.i32(name).filter(|value| *value > 0);
        if let Some(rate) = positive("sample-rate") {
            self.sample_rate = rate.cast_unsigned();
        }
        if let Some(channels) = positive("channel-count") {
            self.channels = u16::try_from(channels).unwrap_or(self.channels);
        }
        self.encoding = format.i32("pcm-encoding").unwrap_or(PCM_16);
    }

    fn is_abandoned(&self) -> bool {
        self.outlet.is_abandoned()
    }
}

/// Whether a packet of the time `told` goes on where the last sound ended.
/// Files round their times, and packets that were cut out of one share its
/// time.
fn is_same(next: Duration, told: Duration) -> bool {
    told <= next + Duration::from_millis(3) && next <= told + Duration::from_millis(500)
}

fn samples(data: &[u8], encoding: i32) -> Result<Vec<f32>, DeviceError> {
    /// 2 to the power of 31.
    const WHOLE: f32 = 2_147_483_648.;
    Ok(match encoding {
        PCM_16 => data
            .as_chunks()
            .0
            .iter()
            .map(|bytes| f32::from(i16::from_ne_bytes(*bytes)) / 32_768.)
            .collect(),
        PCM_FLOAT => data
            .as_chunks()
            .0
            .iter()
            .map(|bytes| f32::from_ne_bytes(*bytes))
            .collect(),
        PCM_8 => data
            .iter()
            .map(|byte| (f32::from(*byte) - 128.) / 128.)
            .collect(),
        PCM_24 => data
            .as_chunks::<3>()
            .0
            .iter()
            .map(|[low, middle, high]| i32::from_le_bytes([0, *low, *middle, *high]) as f32 / WHOLE)
            .collect(),
        PCM_32 => data
            .as_chunks()
            .0
            .iter()
            .map(|bytes| i32::from_ne_bytes(*bytes) as f32 / WHOLE)
            .collect(),
        _ => return Err(DeviceError::Unsupported),
    })
}

pub(super) fn encode(sound: &EncodedAudio, outlet: Outlet<Packet>) -> Result<Encoder, DeviceError> {
    let mut format = format(sound.codec, sound.sample_rate, sound.channels);
    format.set_i32("bitrate", number(sound.bitrate));
    format.set_i32("max-input-size", 1 << 14);
    if sound.codec == AudioCodec::Aac {
        // `AACObjectLC`.
        format.set_i32("aac-profile", 2);
    }
    let codec = start(sound.codec.into(), Direction::Encode, &format, None)?;
    let packets = Packets {
        codec: sound.codec,
        sample_rate: sound.sample_rate,
        outlet,
        start: None,
        count: 0,
    };
    Ok(Encoder {
        runner: Runner::new(codec, packets),
        channels: sound.channels.into(),
        count: 0,
    })
}

pub(super) struct Encoder {
    runner: Runner<Packets>,
    channels: usize,
    /// The moments that went in.
    count: u64,
}

impl Work<AudioBuffer> for Encoder {
    fn push(&mut self, sound: AudioBuffer) -> Result<(), DeviceError> {
        let start = *self.runner.collector.start.get_or_insert(sound.timestamp());
        let mut rest = sound.samples();
        while !rest.is_empty() {
            let time = start + length(self.count, sound.sample_rate());
            let mut moments = 0;
            self.runner.feed(|_packets, _codec, buffer| {
                moments = (buffer.len() / 2).min(rest.len()) / self.channels;
                if moments == 0 {
                    return Err(crate::failure("the buffer of the encoder is too small"));
                }
                let (now, later) = rest.split_at(moments * self.channels);
                rest = later;
                for (to, sample) in buffer.as_chunks_mut().0.iter_mut().zip(now) {
                    *to = quantized(*sample).to_ne_bytes();
                }
                Ok(Filled {
                    size: now.len() * 2,
                    time: u64::try_from(time.as_micros()).unwrap_or(u64::MAX >> 1),
                })
            })?;
            self.count += moments as u64;
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), DeviceError> {
        self.runner.finish()
    }

    fn poll(&mut self) -> Result<Option<Duration>, DeviceError> {
        self.runner.poll()
    }
}

/// Samples beyond full volume are cut.
fn quantized(sample: f32) -> i16 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a number that is too large becomes the largest"
    )]
    let quantized = (sample * 32_767.).round() as i16;
    quantized
}

/// Makes packets of what an encoder gives. It counts the time itself: encoders
/// disagree on how to count their silence at the start.
struct Packets {
    codec: AudioCodec,
    sample_rate: u32,
    outlet: Outlet<Packet>,
    /// The time of the first sound.
    start: Option<Duration>,
    /// The moments in the packets so far. Opus counts 48000 a second.
    count: u64,
}

impl Collect for Packets {
    fn collect(&mut self, output: Output<'_>) -> Result<(), DeviceError> {
        // The app knows them, or has them in each packet.
        if output.is_header() {
            return Ok(());
        }
        let data = output.data()?;
        let (moments, rate) = match self.codec {
            AudioCodec::Opus => (opus_moments(data), 48_000),
            _ => (1024, self.sample_rate),
        };
        let time = self.start.unwrap_or_default() + length(self.count, rate);
        self.count += moments;
        self.outlet.send(Packet::new(data, time));
        Ok(())
    }

    fn is_abandoned(&self) -> bool {
        self.outlet.is_abandoned()
    }
}

/// How much sound an Opus packet has, at 48000 moments a second: RFC 6716,
/// section 3.1.
fn opus_moments(packet: &[u8]) -> u64 {
    let Some(first) = packet.first() else {
        return 0;
    };
    let step = usize::from(first >> 3 & 3);
    let frame = match first >> 3 {
        0..=11 => [480, 960, 1920, 2880][step],
        12..=15 => [480, 960][step & 1],
        _ => [120, 240, 480, 960][step],
    };
    let frames = match first & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => packet.get(1).map_or(0, |count| count & 63),
    };
    frame * u64::from(frames)
}
