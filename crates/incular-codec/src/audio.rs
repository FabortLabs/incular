//! Sound: the streams that the app reads, and what they do to their inputs.

use crate::{
    AudioBuffer, AudioCodec, AudioFormat, AudioOptions, CodecRequest, Feed, HOST, Packet,
    pipe::{BoxedEngine, Pipe, Plan},
    port::Outlet,
    request::{Kind, installed},
    sound::{Sound, with_adts},
    stream::{codec_stream, input},
    test_codecs::TestPacket,
};
use futures_core::Stream;
use incular_platform::device::{DeviceError, DeviceFuture};
use std::{collections::VecDeque, sync::Arc, time::Duration};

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
/// of the stream and may change on the way, and Opus is always decoded at 48000
/// samples a second. A damaged packet is left out, and [`AudioDecoder::lost`]
/// grows.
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
                kinds: VecDeque::new(),
                last: None,
                open: None,
            },
        ),
    }
}

impl AudioDecoder {
    /// How many damaged packets were left out.
    #[must_use]
    pub const fn lost(&self) -> u64 {
        self.pipe.lost()
    }
}

/// Compresses sound with the encoder of the system.
///
/// `sound` is any [`Stream`] of buffers of any length, one after the other. Where
/// their timestamps leave a gap, as when a microphone was muted, the packets
/// have silence or leave one too, so the sound stays in step with a video.
/// Timestamps that do not grow count for nothing. AAC takes the usual sample rates and Opus 48000, 24000, 16000,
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
                next: None,
                is_far: false,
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
    /// Of each packet that is ready, whose own header is gone.
    kinds: VecDeque<Arc<Sound>>,
    /// Of the last packet. Most are alike.
    last: Option<Arc<Sound>>,
    /// Of the engine that runs.
    open: Option<Arc<Sound>>,
}

impl Decoding {
    fn kind(&mut self, sound: Sound) -> Arc<Sound> {
        match &self.last {
            Some(last) if **last == sound => last.clone(),
            _ => self.last.insert(Arc::new(sound)).clone(),
        }
    }
}

impl Plan<Packet, AudioBuffer> for Decoding {
    fn prepare(&mut self, packet: Packet, ready: &mut VecDeque<Packet>) -> Result<(), DeviceError> {
        let is_test = TestPacket::read(packet.data()).is_some();
        if self.format.codec == AudioCodec::Aac && self.format.description.is_none() && !is_test {
            // Decoders count on from the first timestamp.
            for (sound, piece) in Sound::without_adts(packet.data())? {
                let kind = self.kind(sound);
                self.kinds.push_back(kind);
                ready.push_back(Packet::new(piece, packet.timestamp()));
            }
            return Ok(());
        }
        let known = self
            .last
            .clone()
            .filter(|_| self.format.description.is_some() && !is_test);
        let kind = if let Some(kind) = known {
            kind
        } else {
            let mut sound = Sound::new(&self.format, packet.data())?;
            // An encoder changes between one and two channels as it likes. Two
            // hold both.
            if self.format.codec == AudioCodec::Opus
                && !is_test
                && let Some(last) = &self.last
                && last.channels > sound.channels
            {
                sound = (**last).clone();
            }
            self.kind(sound)
        };
        self.kinds.push_back(kind);
        ready.push_back(packet);
        Ok(())
    }

    fn is_other(&self, _next: &Packet) -> bool {
        self.kinds.front() != self.open.as_ref()
    }

    fn open(
        &mut self,
        _first: &Packet,
        outlet: Outlet<AudioBuffer>,
    ) -> DeviceFuture<BoxedEngine<Packet>> {
        self.open = self.kinds.front().cloned();
        let Some(sound) = self.open.as_deref().cloned() else {
            return DeviceFuture::ready(Err(DeviceError::Stopped));
        };
        installed();
        HOST.ask(|reply| CodecRequest(Kind::DecodeAudio(sound, outlet, reply)))
    }

    /// Any packet will do to go on.
    fn recover(&mut self, _ready: &mut VecDeque<Packet>) -> bool {
        true
    }

    fn pushed(&mut self) {
        self.kinds.pop_front();
    }
}

struct Encoding {
    options: AudioOptions,
    /// The sample rate and channels of the engine that runs.
    kind: (u32, u16),
    /// When the sound so far ends.
    next: Option<Duration>,
    /// What is ready comes so much later that an engine of its own takes it.
    is_far: bool,
}

/// Timestamps of microphones are not exact, and clocks differ a little.
const SMALL_GAP: Duration = Duration::from_millis(50);
/// The longest gap that is filled. Encoders lose a few milliseconds when they
/// start again.
const LARGE_GAP: Duration = Duration::from_secs(1);

fn silence((sample_rate, channels): (u32, u16), length: Duration) -> Option<AudioBuffer> {
    let count = length.as_nanos() * u128::from(sample_rate) / 1_000_000_000;
    let samples = usize::try_from(count).ok()? * usize::from(channels);
    AudioBuffer::new(vec![0.; samples], sample_rate, channels)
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
        if buffer.samples().is_empty() {
            return Ok(());
        }
        let mut next = self.next.unwrap_or(buffer.timestamp());
        let gap = buffer.timestamp().saturating_sub(next);
        if gap > SMALL_GAP {
            if gap <= LARGE_GAP
                && kind(&buffer) == self.kind
                && let Some(silence) = silence(self.kind, gap)
            {
                ready.push_back(silence.with_timestamp(next));
            } else {
                self.is_far = true;
            }
            next = buffer.timestamp();
        }
        self.next = Some(next + buffer.duration());
        ready.push_back(buffer);
        Ok(())
    }

    fn is_other(&self, next: &AudioBuffer) -> bool {
        self.is_far || kind(next) != self.kind
    }

    fn open(
        &mut self,
        first: &AudioBuffer,
        outlet: Outlet<Packet>,
    ) -> DeviceFuture<BoxedEngine<AudioBuffer>> {
        self.kind = kind(first);
        self.is_far = false;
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
