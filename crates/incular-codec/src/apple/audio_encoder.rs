//! Packets from sound.

use super::converter::{Converter, Feed, after, packet_format, samples_format};
use crate::{AudioBuffer, AudioCodec, Packet, audio::EncodedAudio, port::Outlet, worker::Work};
use incular_platform::device::DeviceError;
use objc2_audio_toolbox::{
    kAudioConverterApplicableEncodeBitRates, kAudioConverterEncodeBitRate,
    kAudioConverterPropertyMaximumOutputPacketSize,
};
use std::time::Duration;

pub(super) struct SoundEncoder {
    converter: Converter,
    outlet: Outlet<Packet>,
    sample_rate: u32,
    channels: usize,
    /// The samples of each channel in a packet.
    packet_length: u32,
    /// Samples that do not fill a packet yet.
    waiting: Vec<f32>,
    /// Room for one packet.
    room: Vec<u8>,
    /// The time of the first sample.
    start: Option<Duration>,
    /// How many packets there were.
    sent: u64,
}

impl SoundEncoder {
    pub(super) fn open(sound: &EncodedAudio, outlet: Outlet<Packet>) -> Result<Self, DeviceError> {
        let &EncodedAudio {
            codec,
            sample_rate,
            channels,
            bitrate,
        } = sound;
        let packet_length = match codec {
            AudioCodec::Aac => 1024,
            // 20 milliseconds.
            AudioCodec::Opus => sample_rate / 50,
            AudioCodec::Mp3 | AudioCodec::Flac => return Err(DeviceError::Unsupported),
        };
        let converter = Converter::new(
            samples_format(sample_rate.into(), channels.into()),
            packet_format(codec, sample_rate, channels, packet_length),
        )?;
        let ranges = converter.get(kAudioConverterApplicableEncodeBitRates);
        // Without it the codec takes its own idea of a good rate.
        converter.set(kAudioConverterEncodeBitRate, &[nearest(bitrate, &ranges)]);
        let largest = converter
            .get::<u32>(kAudioConverterPropertyMaximumOutputPacketSize)
            .first()
            .map_or(8192, |bytes| *bytes as usize);
        Ok(Self {
            converter,
            outlet,
            sample_rate,
            channels: channels.into(),
            packet_length,
            waiting: Vec::new(),
            room: vec![0; largest.max(1)],
            start: None,
            sent: 0,
        })
    }

    /// Encodes the first `length` of the samples that wait.
    fn encode(&mut self, length: usize, is_last: bool) -> Result<(), DeviceError> {
        let Some(start) = self.start else {
            return Ok(());
        };
        let samples = &self.waiting[..length];
        let feed = Feed {
            // SAFETY: the bytes of numbers, which all have a meaning.
            bytes: unsafe {
                std::slice::from_raw_parts(samples.as_ptr().cast(), size_of_val(samples))
            },
            packets: (length / self.channels) as u32,
            is_last,
        };
        let (sent, outlet) = (&mut self.sent, &self.outlet);
        let (packet_length, sample_rate) = (u64::from(self.packet_length), self.sample_rate);
        self.converter.run(feed, &mut self.room, 1, |packet| {
            let timestamp = after(start, *sent * packet_length, sample_rate);
            *sent += 1;
            outlet.send(Packet::new(packet, timestamp));
        })?;
        self.waiting.drain(..length);
        Ok(())
    }
}

/// The bitrate that the codec has for the sample rate and the channels, from
/// `ranges` of the lowest and highest.
fn nearest(bitrate: u32, ranges: &[[f64; 2]]) -> u32 {
    let bitrate = f64::from(bitrate);
    let nearest = ranges
        .iter()
        .map(|[lowest, highest]| bitrate.max(*lowest).min(*highest))
        .min_by(|a, b| (a - bitrate).abs().total_cmp(&(b - bitrate).abs()));
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "between numbers that fit"
    )]
    let nearest = nearest.unwrap_or(bitrate) as u32;
    nearest
}

impl Work<AudioBuffer> for SoundEncoder {
    fn push(&mut self, buffer: AudioBuffer) -> Result<(), DeviceError> {
        self.start.get_or_insert(buffer.timestamp());
        self.waiting.extend_from_slice(buffer.samples());
        // A converter may forget a part of a packet when nothing follows it
        // at once.
        let whole = self.packet_length as usize * self.channels;
        let length = self.waiting.len() - self.waiting.len() % whole;
        if length == 0 {
            return Ok(());
        }
        self.encode(length, false)
    }

    fn finish(&mut self) -> Result<(), DeviceError> {
        self.encode(self.waiting.len(), true)
    }
}
