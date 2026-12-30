//! Sound: AAC in both ways, and decoders for MP3, Opus and FLAC.

use super::{
    sample::{self, Times},
    transform::{Client, Device, Machine, Search},
};
use crate::{AudioBuffer, AudioCodec, Packet, audio::EncodedAudio, port::Outlet, sound::Sound};
use incular_platform::device::DeviceError;
use std::time::Duration;
use windows::{
    Win32::{
        Foundation::E_FAIL,
        Media::MediaFoundation::{
            IMFMediaType, IMFSample, MF_E_INVALIDMEDIATYPE, MF_MT_AAC_PAYLOAD_TYPE,
            MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE,
            MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
            MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_MT_USER_DATA, MFAudioFormat_AAC,
            MFAudioFormat_FLAC, MFAudioFormat_Float, MFAudioFormat_MP3, MFAudioFormat_Opus,
            MFAudioFormat_PCM, MFCreateMediaType, MFMediaType_Audio, MFT_CATEGORY_AUDIO_DECODER,
            MFT_CATEGORY_AUDIO_ENCODER, MFT_REGISTER_TYPE_INFO,
        },
    },
    core::{Error, GUID, Result},
};

const fn subtype(codec: AudioCodec) -> GUID {
    match codec {
        AudioCodec::Aac => MFAudioFormat_AAC,
        AudioCodec::Opus => MFAudioFormat_Opus,
        AudioCodec::Mp3 => MFAudioFormat_MP3,
        AudioCodec::Flac => MFAudioFormat_FLAC,
    }
}

fn kind_of(codec: AudioCodec) -> MFT_REGISTER_TYPE_INFO {
    MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Audio,
        guidSubtype: subtype(codec),
    }
}

fn audio_type(subtype: GUID, sample_rate: u32, channels: u16, bits: u32) -> Result<IMFMediaType> {
    // SAFETY: calls with live objects and constants of Media Foundation.
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
        kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, sample_rate)?;
        kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels.into())?;
        kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, bits)?;
        Ok(kind)
    }
}

/// Whether its decoder does not work here. The one for FLAC takes the type, and
/// then a call to it never returns.
fn is_broken(codec: AudioCodec) -> bool {
    codec == AudioCodec::Flac
}

pub(super) fn can_decode(codec: AudioCodec) -> bool {
    if is_broken(codec) {
        return false;
    }
    let sound = Sound {
        codec,
        sample_rate: 48_000,
        channels: 2,
        description: match codec {
            // AAC-LC, 48000 samples a second, two channels.
            AudioCodec::Aac => Some(vec![0x11, 0x90]),
            _ => None,
        },
    };
    decoders(codec)
        .first(|device| set_up_decoder(&device, &sound))
        .is_ok()
}

pub(super) fn open_decoder(
    sound: &Sound,
    outlet: &Outlet<AudioBuffer>,
) -> std::result::Result<Machine<Decoder>, DeviceError> {
    if is_broken(sound.codec) {
        return Err(DeviceError::Unsupported);
    }
    decoders(sound.codec).first(|device| {
        let format = set_up_decoder(&device, sound)?;
        let decoder = Decoder {
            outlet: outlet.clone(),
            channels: sound.channels,
            format,
            times: Times::default(),
            last: None,
            next: Duration::ZERO,
        };
        Machine::start(device, decoder)
    })
}

fn decoders(codec: AudioCodec) -> Search {
    Search {
        category: MFT_CATEGORY_AUDIO_DECODER,
        input: Some(kind_of(codec)),
        output: None,
        hardware: false,
    }
}

fn set_up_decoder(device: &Device, sound: &Sound) -> Result<Format> {
    let mut answer = Err(MF_E_INVALIDMEDIATYPE.into());
    for headers in headers(sound) {
        let input = audio_type(subtype(sound.codec), sound.sample_rate, sound.channels, 16)?;
        // SAFETY: plain setters.
        unsafe {
            if sound.codec == AudioCodec::Aac {
                // Without ADTS.
                input.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
            }
            if !headers.is_empty() {
                input.SetBlob(&MF_MT_USER_DATA, &headers)?;
            }
        }
        answer = device.set_input(&input);
        if answer.is_ok() {
            break;
        }
    }
    answer?;
    Format::choose(device, sound.channels)
}

/// The forms of a stream's headers to offer to the decoder, in turn.
fn headers(sound: &Sound) -> Vec<Vec<u8>> {
    let description = sound.description.clone().unwrap_or_default();
    match sound.codec {
        AudioCodec::Mp3 => vec![Vec::new()],
        // The end of a `HEAACWAVEINFO`: raw AAC, of a profile that is not
        // named.
        AudioCodec::Aac => vec![[&[0, 0, 0xfe, 0, 0, 0, 0, 0, 0, 0, 0, 0], &*description].concat()],
        // Microsoft does not document what these two want. The packets of one or
        // two channels say all of it themselves, and Chromium and Firefox leave
        // the headers out.
        AudioCodec::Opus if sound.channels > 2 => vec![description],
        AudioCodec::Opus | AudioCodec::Flac => vec![Vec::new(), description],
    }
}

/// What the samples of a decoder are like.
#[derive(Clone, Copy)]
struct Format {
    sample_rate: u32,
    channels: u16,
    number: Number,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Number {
    Float,
    Short,
    /// In three bytes.
    Long,
    /// In four bytes.
    Longest,
}

impl Number {
    fn append(self, bytes: &[u8], samples: &mut Vec<f32>) {
        match self {
            Self::Float => {
                samples.extend(
                    bytes
                        .as_chunks()
                        .0
                        .iter()
                        .map(|four| f32::from_le_bytes(*four)),
                );
            }
            Self::Short => samples.extend(
                bytes
                    .as_chunks()
                    .0
                    .iter()
                    .map(|two| f32::from(i16::from_le_bytes(*two)) / 32_768.),
            ),
            Self::Long => samples.extend(bytes.as_chunks().0.iter().map(|[low, middle, high]| {
                i32::from_le_bytes([0, *low, *middle, *high]) as f32 / 2_147_483_648.
            })),
            Self::Longest => samples.extend(
                bytes
                    .as_chunks()
                    .0
                    .iter()
                    .map(|four| i32::from_le_bytes(*four) as f32 / 2_147_483_648.),
            ),
        }
    }
}

impl Format {
    /// Takes the output with all channels, and with floats if there are any:
    /// decoders also offer to mix the channels.
    fn choose(device: &Device, channels: u16) -> Result<Self> {
        let (kind, _) = device
            .outputs()
            .filter_map(|kind| {
                let format = Self::read(&kind).ok()?;
                Some((kind, format))
            })
            .max_by_key(|(_, format)| (format.channels == channels, format.number == Number::Float))
            .ok_or(MF_E_INVALIDMEDIATYPE)?;
        device.set_output(&kind)?;
        Self::read(&kind)
    }

    fn read(kind: &IMFMediaType) -> Result<Self> {
        // SAFETY: plain getters.
        let (subtype, sample_rate, channels, bits) = unsafe {
            (
                kind.GetGUID(&MF_MT_SUBTYPE)?,
                kind.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?,
                kind.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?,
                kind.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE)?,
            )
        };
        let number = match bits {
            32 if subtype == MFAudioFormat_Float => Number::Float,
            16 if subtype == MFAudioFormat_PCM => Number::Short,
            24 if subtype == MFAudioFormat_PCM => Number::Long,
            32 if subtype == MFAudioFormat_PCM => Number::Longest,
            _ => return Err(MF_E_INVALIDMEDIATYPE.into()),
        };
        Ok(Self {
            sample_rate,
            channels: u16::try_from(channels).map_err(|_| MF_E_INVALIDMEDIATYPE)?,
            number,
        })
    }
}

pub(super) struct Decoder {
    outlet: Outlet<AudioBuffer>,
    /// Of the packets.
    channels: u16,
    format: Format,
    times: Times,
    /// The time that the decoder gave the last output.
    last: Option<i64>,
    /// When the last output ended.
    next: Duration,
}

impl Client for Decoder {
    type Input = Packet;

    fn give(
        &mut self,
        _device: &Device,
        packet: Packet,
    ) -> std::result::Result<IMFSample, DeviceError> {
        let data = packet.data();
        sample::filled(data.len(), 0, |bytes| bytes.copy_from_slice(data))
            .and_then(|sample| {
                self.times
                    .stamp(&sample, packet.timestamp(), Duration::ZERO)?;
                Ok(sample)
            })
            .map_err(|cause| super::error(&cause))
    }

    fn take(&mut self, _device: &Device, sample: &IMFSample) -> Result<()> {
        let mut samples = Vec::new();
        sample::read(sample, |bytes| {
            self.format.number.append(bytes, &mut samples);
        })?;
        if samples.is_empty() {
            return Ok(());
        }
        let buffer = AudioBuffer::new(samples, self.format.sample_rate, self.format.channels)
            .ok_or_else(|| Error::new(E_FAIL, "the decoder gave a part of a sample"))?;
        // SAFETY: a plain getter.
        let time = self.time(unsafe { sample.GetSampleTime() }.ok());
        self.next = time + buffer.duration();
        self.outlet.send(buffer.with_timestamp(time));
        Ok(())
    }

    fn renew(&mut self, device: &Device) -> Result<()> {
        self.format = Format::choose(device, self.channels)?;
        Ok(())
    }

    fn is_abandoned(&self) -> bool {
        self.outlet.is_abandoned()
    }
}

impl Decoder {
    /// Several outputs may be of one packet, or of packets that share a time.
    /// Those follow each other.
    fn time(&mut self, ticks: Option<i64>) -> Duration {
        match ticks {
            Some(ticks) if self.last != Some(ticks) => {
                self.last = Some(ticks);
                self.times.find(Some(ticks))
            }
            _ => self.next,
        }
    }
}

pub(super) fn can_encode(codec: AudioCodec) -> bool {
    let sound = EncodedAudio {
        codec,
        sample_rate: 48_000,
        channels: 2,
        bitrate: 128_000,
    };
    encoders(codec).is_ok_and(|encoders| {
        encoders
            .first(|device| set_up_encoder(&device, &sound))
            .is_ok()
    })
}

pub(super) fn open_encoder(
    sound: &EncodedAudio,
    outlet: &Outlet<Packet>,
) -> std::result::Result<Machine<Encoder>, DeviceError> {
    encoders(sound.codec)?.first(|device| {
        set_up_encoder(&device, sound)?;
        let encoder = Encoder {
            outlet: outlet.clone(),
            sample_rate: sound.sample_rate,
            start: None,
            given: 0,
            taken: 0,
        };
        Machine::start(device, encoder)
    })
}

/// Windows has only the one for AAC.
fn encoders(codec: AudioCodec) -> std::result::Result<Search, DeviceError> {
    if codec != AudioCodec::Aac {
        return Err(DeviceError::Unsupported);
    }
    Ok(Search {
        category: MFT_CATEGORY_AUDIO_ENCODER,
        input: Some(MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Audio,
            guidSubtype: MFAudioFormat_PCM,
        }),
        output: Some(kind_of(codec)),
        hardware: false,
    })
}

fn set_up_encoder(device: &Device, sound: &EncodedAudio) -> Result<()> {
    /// The only rates it has, whatever the number of channels.
    const BYTES_PER_SECOND: [u32; 4] = [12_000, 16_000, 20_000, 24_000];
    let &EncodedAudio {
        sample_rate,
        channels,
        bitrate,
        ..
    } = sound;
    let bytes = BYTES_PER_SECOND
        .into_iter()
        .min_by_key(|bytes| bytes.abs_diff(bitrate / 8))
        .unwrap_or(BYTES_PER_SECOND[0]);
    let input = audio_type(MFAudioFormat_PCM, sample_rate, channels, 16)?;
    let output = audio_type(MFAudioFormat_AAC, sample_rate, channels, 16)?;
    let block = u32::from(channels) * 2;
    // SAFETY: plain setters.
    unsafe {
        input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, block)?;
        input.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, block * sample_rate)?;
        output.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes)?;
        output.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
    }
    device.set_input(&input)?;
    device.set_output(&output)
}

/// How many samples of each channel an AAC packet has.
const PACKET: u64 = 1024;

pub(super) struct Encoder {
    outlet: Outlet<Packet>,
    sample_rate: u32,
    /// The time of the first buffer.
    start: Option<Duration>,
    /// Samples of each channel that went in.
    given: u64,
    /// Packets that came out.
    taken: u64,
}

impl Encoder {
    /// How long `samples` of each channel last.
    fn duration(&self, samples: u64) -> Duration {
        let rate = u64::from(self.sample_rate);
        Duration::from_secs(samples / rate)
            + Duration::from_nanos(samples % rate * 1_000_000_000 / rate)
    }
}

impl Client for Encoder {
    type Input = AudioBuffer;

    fn give(
        &mut self,
        _device: &Device,
        buffer: AudioBuffer,
    ) -> std::result::Result<IMFSample, DeviceError> {
        self.start.get_or_insert(buffer.timestamp());
        let samples = buffer.samples();
        let begin = sample::ticks(self.duration(self.given));
        self.given += samples.len() as u64 / u64::from(buffer.channels());
        let end = sample::ticks(self.duration(self.given));
        sample::filled(samples.len() * 2, 0, |bytes| {
            for (two, sample) in bytes.as_chunks_mut().0.iter_mut().zip(samples) {
                // A number that is none becomes silence.
                *two = ((sample.clamp(-1., 1.) * 32_767.).round() as i16).to_le_bytes();
            }
        })
        .and_then(|sample| {
            // SAFETY: plain setters. The encoder divides by the duration.
            unsafe {
                sample.SetSampleTime(begin)?;
                sample.SetSampleDuration((end - begin).max(1))?;
            }
            Ok(sample)
        })
        .map_err(|cause| super::error(&cause))
    }

    fn take(&mut self, _device: &Device, sample: &IMFSample) -> Result<()> {
        let data = sample::read(sample, <[u8]>::to_vec)?;
        if !data.is_empty() {
            let time = self.start.unwrap_or_default() + self.duration(self.taken * PACKET);
            self.taken += 1;
            self.outlet.send(Packet::new(data, time));
        }
        Ok(())
    }

    fn renew(&mut self, device: &Device) -> Result<()> {
        // It never does.
        device.set_output(&device.output()?)
    }

    fn is_abandoned(&self) -> bool {
        self.outlet.is_abandoned()
    }
}
