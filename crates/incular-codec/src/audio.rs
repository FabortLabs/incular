//! Sound: the streams that the app reads, and what they do to their inputs.

use crate::{
    AudioBuffer, AudioCodec, AudioFormat, AudioOptions, CodecRequest, Feed, HOST, Packet,
    pipe::{BoxedEngine, Pipe, Plan},
    port::Outlet,
    request::{Kind, installed},
    sound::{Sound, with_adts, without_adts},
    stream::{codec_stream, input},
    test_codecs::TestPacket,
};
use futures_core::Stream;
use incular_platform::device::{DeviceError, DeviceFuture};
use std::collections::VecDeque;

codec_stream! {
    /// The sound of a compressed track, from [`decode_audio`].
    ///
    /// It is a [`Stream`] of `Result`s, whose error is always the last. Dropping
    /// this stops the decoder.
    AudioDecoder: Packet => AudioBuffer
}

codec_stream! {
    /// The packets of a sound that is being compressed, from [`encode_audio`].
    ///
    /// It is a [`Stream`] of `Result`s, whose error is always the last. Dropping
    /// this stops the encoder.
    AudioEncoder: AudioBuffer => Packet
}

/// Decodes sound with the decoder of the system.
///
/// `packets` is any [`Stream`], as in [`decode_video`](crate::decode_video).
/// Each holds one frame of the codec. The sample rate and the channels are those
/// of the stream, and Opus is always decoded at 48000 samples a second.
///
/// ```
/// use incular_codec::{self as codec, AudioCodec, Packet};
/// use incular_platform::device::DeviceError;
///
/// async fn samples(packets: Vec<Packet>) -> Result<Vec<f32>, DeviceError> {
///     let mut sound = codec::decode_audio(AudioCodec::Aac, codec::from_iter(packets));
///     let mut samples = Vec::new();
///     while let Some(buffer) = sound.try_next().await? {
///         samples.extend_from_slice(buffer.samples());
///     }
///     Ok(samples)
/// }
/// ```
///
/// A codec that the system lacks ends the stream with
/// [`DeviceError::Unsupported`]; ask [`can_decode`](crate::can_decode) first.
pub fn decode_audio<S>(format: impl Into<AudioFormat>, packets: S) -> AudioDecoder
where
    S: Stream<Item: Feed<Packet>> + Send + 'static,
{
    AudioDecoder {
        pipe: Pipe::new(
            input(packets),
            Decoding {
                format: format.into(),
                next: None,
                is_open: false,
            },
        ),
    }
}

/// Compresses sound with the encoder of the system.
///
/// `sound` is any [`Stream`] of buffers of any length, one after the other
/// without gaps. AAC takes the usual sample rates and Opus 48000, 24000, 16000,
/// 12000 and 8000, both with one or two channels; anything else is
/// [`DeviceError::Unsupported`].
///
/// AAC packets have an ADTS header each: written one after the other, they are
/// a file that players open. Opus packets are as WebM and MP4 hold them. Both
/// codecs start with a few milliseconds of silence that they need.
pub fn encode_audio<S>(options: impl Into<AudioOptions>, sound: S) -> AudioEncoder
where
    S: Stream<Item: Feed<AudioBuffer>> + Send + 'static,
{
    AudioEncoder {
        pipe: Pipe::new(
            input(sound),
            Encoding {
                options: options.into(),
                kind: (0, 0),
            },
        ),
    }
}

/// What a system needs to open a sound encoder.
#[derive(Clone, Debug)]
pub(crate) struct EncodedAudio {
    pub(crate) codec: AudioCodec,
    pub(crate) sample_rate: u32,
    /// One or two.
    pub(crate) channels: u16,
    pub(crate) bitrate: u32,
}

struct Decoding {
    format: AudioFormat,
    /// Of the first packet, whose header is gone when the engine opens.
    next: Option<Sound>,
    is_open: bool,
}

impl Plan<Packet, AudioBuffer> for Decoding {
    fn prepare(&mut self, packet: Packet, ready: &mut VecDeque<Packet>) -> Result<(), DeviceError> {
        if self.next.is_none() {
            self.next = Some(Sound::new(&self.format, packet.data())?);
        }
        if self.format.codec == AudioCodec::Aac
            && self.format.description.is_none()
            && TestPacket::read(packet.data()).is_none()
        {
            // Decoders count on from the first timestamp.
            for piece in without_adts(packet.data())? {
                ready.push_back(Packet::new(piece, packet.timestamp()));
            }
        } else {
            ready.push_back(packet);
        }
        Ok(())
    }

    fn is_other(&self, _next: &Packet) -> bool {
        !self.is_open
    }

    fn open(
        &mut self,
        _first: &Packet,
        outlet: Outlet<AudioBuffer>,
    ) -> DeviceFuture<BoxedEngine<Packet>> {
        let Some(sound) = self.next.clone() else {
            return DeviceFuture::ready(Err(DeviceError::Stopped));
        };
        self.is_open = true;
        installed();
        HOST.ask(|reply| CodecRequest(Kind::DecodeAudio(sound, outlet, reply)))
    }
}

struct Encoding {
    options: AudioOptions,
    /// The sample rate and channels of the engine that runs.
    kind: (u32, u16),
}

fn kind(buffer: &AudioBuffer) -> (u32, u16) {
    (buffer.sample_rate(), buffer.channels())
}

impl Plan<AudioBuffer, Packet> for Encoding {
    fn prepare(
        &mut self,
        buffer: AudioBuffer,
        ready: &mut VecDeque<AudioBuffer>,
    ) -> Result<(), DeviceError> {
        if !buffer.samples().is_empty() {
            ready.push_back(buffer);
        }
        Ok(())
    }

    fn is_other(&self, next: &AudioBuffer) -> bool {
        kind(next) != self.kind
    }

    fn open(
        &mut self,
        first: &AudioBuffer,
        outlet: Outlet<Packet>,
    ) -> DeviceFuture<BoxedEngine<AudioBuffer>> {
        self.kind = kind(first);
        let (sample_rate, channels) = self.kind;
        let codec = self.options.codec;
        let is_rate = match codec {
            AudioCodec::Aac => with_adts(&[], sample_rate, channels).is_some(),
            AudioCodec::Opus => matches!(sample_rate, 48_000 | 24_000 | 16_000 | 12_000 | 8_000),
            AudioCodec::Mp3 | AudioCodec::Flac => false,
        };
        if !is_rate || !matches!(channels, 1 | 2) {
            return DeviceFuture::ready(Err(DeviceError::Unsupported));
        }
        let default = 64_000 * u32::from(channels);
        let sound = EncodedAudio {
            codec,
            sample_rate,
            channels,
            bitrate: self.options.bitrate.unwrap_or(default),
        };
        installed();
        HOST.ask(|reply| CodecRequest(Kind::EncodeAudio(sound, outlet, reply)))
    }

    fn complete(&self, packet: Packet) -> Packet {
        // Each can be decoded alone.
        let packet = packet.with_key(true);
        if self.options.codec != AudioCodec::Aac || TestPacket::read(packet.data()).is_some() {
            return packet;
        }
        match with_adts(packet.data(), self.kind.0, self.kind.1) {
            Some(data) => packet.with_data(data),
            None => packet,
        }
    }
}
