use super::{
    coder,
    js::{self, Class, JsAudioData, JsChunk, object},
};
use crate::{
    AudioBuffer, AudioCodec, Packet,
    audio::EncodedAudio,
    pipe::BoxedEngine,
    port::Outlet,
    sound::{Sound, opus_head},
};
use incular_platform::device::DeviceError;
use js_sys::{Float32Array, Uint8Array};
use std::time::Duration;
use wasm_bindgen::{JsCast as _, JsValue};

pub(super) async fn can_decode(codec: AudioCodec) -> bool {
    let description = match codec {
        // AAC-LC with 44100 samples a second and two channels.
        AudioCodec::Aac => Some(vec![0x12, 0x10]),
        AudioCodec::Opus => Some(opus_head(2)),
        AudioCodec::Mp3 => None,
        AudioCodec::Flac => Some(usual_flac()),
    };
    let sound = Sound {
        codec,
        sample_rate: if codec == AudioCodec::Opus {
            48_000
        } else {
            44_100
        },
        channels: 2,
        description,
    };
    let config = decoder_config(&sound);
    Class::AudioDecoder.choose(vec![config]).await.is_some()
}

/// The start of a file with blocks of 4096 samples, 44100 samples a second, two
/// channels and 16 bits.
fn usual_flac() -> Vec<u8> {
    let mut start = b"fLaC\x80\0\0\x22\x10\0\x10\0\0\0\0\0\0\0\x0a\xc4\x42\xf0".to_vec();
    // An unknown length and an unknown checksum.
    start.resize(4 + 4 + 34, 0);
    start
}

pub(super) async fn can_encode(codec: AudioCodec) -> bool {
    let configs = encoder_configs(&EncodedAudio {
        codec,
        sample_rate: 48_000,
        channels: 2,
        bitrate: 128_000,
    });
    Class::AudioEncoder.choose(configs).await.is_some()
}

fn decoder_config(sound: &Sound) -> JsValue {
    let description = sound.description.as_deref();
    let name = match sound.codec {
        AudioCodec::Aac => format!("mp4a.40.{}", description.map_or(2, aac_kind)),
        AudioCodec::Opus => "opus".to_owned(),
        AudioCodec::Mp3 => "mp3".to_owned(),
        AudioCodec::Flac => "flac".to_owned(),
    };
    let config = object([
        ("codec", name.into()),
        ("sampleRate", sound.sample_rate.into()),
        ("numberOfChannels", sound.channels.into()),
    ]);
    if let Some(description) = description {
        js::set(&config, "description", &Uint8Array::from(description));
    }
    config
}

/// The audio object type of an `AudioSpecificConfig`.
fn aac_kind(config: &[u8]) -> u8 {
    match *config {
        [first, second, ..] if first >> 3 == 31 => 32 + ((first & 7) << 3 | second >> 5),
        [first, ..] => first >> 3,
        [] => 2,
    }
}

pub(super) async fn decode(
    sound: Sound,
    outlet: Outlet<AudioBuffer>,
) -> Result<BoxedEngine<Packet>, DeviceError> {
    let config = decoder_config(&sound);
    let config = Class::AudioDecoder.choose(vec![config]).await;
    // The last output: the time that the browser gave it, and its end.
    let mut last: Option<(f64, Duration)> = None;
    coder::open(
        Class::AudioDecoder,
        &config.ok_or(DeviceError::Unsupported)?,
        outlet,
        |decoder, times, packet: Packet| {
            let time = times.add(packet.timestamp());
            // Each can be decoded alone.
            let chunk = js::chunk("EncodedAudioChunk", packet.data(), time, true)?;
            let decoded = decoder.decode(&chunk);
            decoded.map_err(|error| js::failure(&error))
        },
        move |data, times| {
            let data: JsAudioData = data.unchecked_into();
            let micros = js::number(&data, "timestamp");
            let buffer = read(&data);
            data.close();
            // Several packets may have come with one timestamp.
            let time = match last {
                Some((before, end)) if before == micros => end,
                _ => times.take(micros),
            };
            let buffer = buffer?.with_timestamp(time);
            last = Some((micros, time + buffer.duration()));
            Ok(buffer)
        },
    )
}

fn read(data: &JsAudioData) -> Result<AudioBuffer, DeviceError> {
    let count = |name| js::number(data, name) as u32;
    let (moments, channels) = (count("numberOfFrames"), count("numberOfChannels"));
    let samples = if js::get(data, "format") == "f32" {
        copy(data, 0, "f32", moments * channels)?
    } else {
        // The one conversion that every browser has.
        let mut samples = vec![0.; moments as usize * channels as usize];
        for channel in 0..channels {
            let plane = copy(data, channel, "f32-planar", moments)?;
            let places = samples.iter_mut().skip(channel as usize);
            for (place, sample) in places.step_by(channels as usize).zip(plane) {
                *place = sample;
            }
        }
        samples
    };
    AudioBuffer::new(samples, count("sampleRate"), channels as u16)
        .ok_or_else(|| crate::failure("the browser decoded no sound"))
}

fn copy(
    data: &JsAudioData,
    plane: u32,
    format: &str,
    length: u32,
) -> Result<Vec<f32>, DeviceError> {
    let samples = Float32Array::new_with_length(length);
    let options = object([("planeIndex", plane.into()), ("format", format.into())]);
    data.copy_to(&samples, &options)
        .map_err(|error| js::failure(&error))?;
    Ok(samples.to_vec())
}

/// With the bits that were asked for, then with the nearest that every encoder
/// of AAC has, as that of Windows has no others, and then as the browser likes.
fn encoder_configs(sound: &EncodedAudio) -> Vec<JsValue> {
    let (name, own) = match sound.codec {
        AudioCodec::Aac => ("mp4a.40.2", "aac"),
        AudioCodec::Opus => ("opus", "opus"),
        AudioCodec::Mp3 | AudioCodec::Flac => return Vec::new(),
    };
    let nearest = [96_000, 128_000, 160_000, 192_000]
        .into_iter()
        .min_by_key(|bits: &u32| bits.abs_diff(sound.bitrate));
    [Some(sound.bitrate), nearest, None]
        .map(|bitrate| {
            let config = object([
                ("codec", name.into()),
                ("sampleRate", sound.sample_rate.into()),
                ("numberOfChannels", sound.channels.into()),
                // Packets without headers.
                (own, object([("format", own.into())])),
            ]);
            if let Some(bitrate) = bitrate {
                js::set(&config, "bitrate", &bitrate.into());
            }
            config
        })
        .into()
}

pub(super) async fn encode(
    sound: EncodedAudio,
    outlet: Outlet<Packet>,
) -> Result<BoxedEngine<AudioBuffer>, DeviceError> {
    let configs = encoder_configs(&sound);
    let config = Class::AudioEncoder.choose(configs).await;
    // The end of the last buffer. The next one follows it without a gap.
    let mut end: Option<Duration> = None;
    coder::open(
        Class::AudioEncoder,
        &config.ok_or(DeviceError::Unsupported)?,
        outlet,
        move |encoder, times, buffer: AudioBuffer| {
            let start = end.unwrap_or(buffer.timestamp());
            end = Some(start + buffer.duration());
            let data = audio_data(&buffer, times.add(start))?;
            // It takes a reference of its own.
            let encoded = encoder.encode(&data, &JsValue::UNDEFINED);
            data.close();
            encoded.map_err(|error| js::failure(&error))
        },
        |chunk, times| {
            let chunk: JsChunk = chunk.unchecked_into();
            let time = times.take(js::number(&chunk, "timestamp"));
            Ok(Packet::new(chunk.bytes()?, time))
        },
    )
}

fn audio_data(buffer: &AudioBuffer, time: f64) -> Result<JsAudioData, DeviceError> {
    let moments = buffer.samples().len() / usize::from(buffer.channels());
    let init = object([
        ("format", "f32".into()),
        ("sampleRate", buffer.sample_rate().into()),
        ("numberOfFrames", (moments as u32).into()),
        ("numberOfChannels", buffer.channels().into()),
        ("timestamp", time.into()),
        ("data", Float32Array::from(buffer.samples()).into()),
    ]);
    js::construct("AudioData", &init).map(JsValue::unchecked_into)
}
