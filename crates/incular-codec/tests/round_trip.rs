//! Sends video and sound through the encoders and decoders of whichever system
//! runs this. A codec that it lacks is left out, and printed.

use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use incular_codec::{
    self as codec, AudioBuffer, AudioCodec, AudioFormat, AudioOptions, Codec, Packet, VideoCodec,
    VideoDecoder, VideoEncoder, VideoFormat, VideoOptions,
};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_video::{RgbLayout, Rotation, VideoFrame};
use std::{
    f32::consts::TAU,
    future::Future,
    pin::pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread::{self, Thread},
    time::{Duration, Instant},
};

const VIDEO: [VideoCodec; 5] = [
    VideoCodec::H264,
    VideoCodec::H265,
    VideoCodec::Vp8,
    VideoCodec::Vp9,
    VideoCodec::Av1,
];

/// Longer than any codec takes on a busy computer.
const PATIENCE: Duration = Duration::from_secs(30);
/// Long enough for an encoder that does not wait for the next frame.
const SOON: Duration = Duration::from_secs(5);

struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// The result, or `None` if it takes too long.
fn wait<T>(future: impl Future<Output = T>, limit: Duration) -> Option<T> {
    let end = Instant::now() + limit;
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut future = pin!(future);
    loop {
        if let Poll::Ready(result) = future.as_mut().poll(&mut Context::from_waker(&waker)) {
            return Some(result);
        }
        let left = end.checked_duration_since(Instant::now())?;
        thread::park_timeout(left);
    }
}

fn soon<T>(future: impl Future<Output = Result<T, DeviceError>>) -> T {
    wait(future, PATIENCE)
        .expect("it takes too long")
        .expect("the codec works")
}

fn has(codec: impl Into<Codec>) -> bool {
    let codec = codec.into();
    let has = soon(codec::can_encode(codec)) && soon(codec::can_decode(codec));
    if !has {
        println!("this system does not both encode and decode {codec:?}");
    }
    has
}

const SIZE: (u32, u32) = (320, 240);
/// In milliseconds, which every system can count.
const FIRST: u64 = 5000;
const STEP: u64 = 40;

fn time(index: usize) -> Duration {
    Duration::from_millis(FIRST + STEP * index as u64)
}

/// The colors of the left and the right half of a frame. Neighbors differ in
/// both.
fn colors(index: usize) -> [[u8; 3]; 2] {
    const COLORS: [[u8; 3]; 5] = [
        [200, 50, 50],
        [50, 180, 60],
        [60, 60, 200],
        [200, 200, 60],
        [120, 120, 120],
    ];
    [COLORS[index % 5], COLORS[(index + 2) % 5]]
}

/// A frame of two colors with a white block that moves along the top.
fn frame(index: usize, (width, height): (u32, u32)) -> VideoFrame {
    let [left, right] = colors(index);
    let block = index as u32 * 16 % width;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let [red, green, blue] = if y < 16 && (block..block + 16).contains(&x) {
                [255; 3]
            } else if x < width / 2 {
                left
            } else {
                right
            };
            pixels.extend_from_slice(&[red, green, blue, 255]);
        }
    }
    let size = PhysicalSize::new(width, height);
    let frame = VideoFrame::from_rgb(RgbLayout::Rgba, size, pixels).unwrap();
    frame.with_timestamp(time(index))
}

fn film(count: usize) -> Vec<VideoFrame> {
    (0..count).map(|index| frame(index, SIZE)).collect()
}

fn assert_color(frame: &VideoFrame, (x, y): (u32, u32), wanted: [u8; 3]) {
    let size = frame.size();
    let pixels = soon(frame.read()).to_rgba();
    let start = (y * size.width + x) as usize * 4;
    let seen = &pixels[start..][..3];
    let is_close = seen
        .iter()
        .zip(wanted)
        .all(|(seen, wanted)| seen.abs_diff(wanted) <= 25);
    assert!(
        is_close,
        "{seen:?} is not {wanted:?} at {x}, {y} of {frame:?}"
    );
}

/// Whether it is frame `index` of a [`film`].
fn assert_shows(frame: &VideoFrame, index: usize) {
    let PhysicalSize { width, height } = frame.size();
    let [left, right] = colors(index);
    assert_color(frame, (width / 4, height / 2), left);
    assert_color(frame, (width * 3 / 4, height / 2), right);
}

/// Enough bits for frames that have little in common.
fn options(codec: VideoCodec) -> VideoOptions {
    VideoOptions::new(codec).bitrate(4_000_000).frame_rate(25)
}

fn encode(options: VideoOptions, frames: Vec<VideoFrame>) -> Vec<Packet> {
    let mut encoder = codec::encode_video(options, codec::from_iter(frames));
    let mut packets = Vec::new();
    while let Some(packet) = soon(encoder.try_next()) {
        packets.push(packet);
    }
    packets
}

fn decode(format: impl Into<VideoFormat>, packets: Vec<Packet>) -> Vec<VideoFrame> {
    let mut decoder = codec::decode_video(format, codec::from_iter(packets));
    let mut frames = Vec::new();
    while let Some(frame) = soon(decoder.try_next()) {
        // As apps do: decoders have only a few buffers.
        let size = frame.size();
        let pixels = soon(frame.read()).to_rgba();
        let copy = VideoFrame::from_rgb(RgbLayout::Rgba, size, pixels).unwrap();
        frames.push(copy.with_timestamp(frame.timestamp()));
    }
    frames
}

#[test]
fn a_video_comes_back() {
    for codec in VIDEO.into_iter().filter(|codec| has(*codec)) {
        println!("{codec:?}");
        let packets = encode(options(codec), film(12));
        let times: Vec<_> = packets.iter().map(Packet::timestamp).collect();
        assert_eq!(times, (0..12).map(time).collect::<Vec<_>>());
        assert!(packets[0].is_key());
        assert!(packets.iter().all(|packet| !packet.data().is_empty()));

        let frames = decode(codec, packets);
        assert_eq!(frames.len(), 12);
        for (index, frame) in frames.iter().enumerate() {
            assert_eq!(frame.timestamp(), time(index));
            assert_eq!(frame.size(), PhysicalSize::new(SIZE.0, SIZE.1));
            assert_shows(frame, index);
        }
    }
}

/// An encoder that gets its frames one by one.
fn live(codec: VideoCodec) -> (UnboundedSender<VideoFrame>, VideoEncoder) {
    let (sender, frames): (_, UnboundedReceiver<VideoFrame>) = unbounded();
    (sender, codec::encode_video(options(codec), frames))
}

#[test]
fn a_viewer_can_join_late() {
    for codec in VIDEO.into_iter().filter(|codec| has(*codec)) {
        println!("{codec:?}");
        let (sender, mut encoder) = live(codec);
        for frame in film(4) {
            sender.unbounded_send(frame).unwrap();
        }
        let first = soon(encoder.try_next()).unwrap();
        assert!(first.is_key());
        encoder.request_key_frame();
        for index in 4..12 {
            sender.unbounded_send(frame(index, SIZE)).unwrap();
        }
        drop(sender);
        let mut packets = Vec::new();
        while let Some(packet) = soon(encoder.try_next()) {
            packets.push(packet);
        }
        assert_eq!(packets.len(), 11);
        let key = packets
            .iter()
            .position(Packet::is_key)
            .expect("a key frame");
        // The first of the rest is skipped if it needs those before it.
        let frames = decode(codec, packets.split_off(key.min(1)));
        let start = 1 + key;
        assert_eq!(frames.len(), 12 - start);
        for (frame, index) in frames.iter().zip(start..) {
            assert_eq!(frame.timestamp(), time(index));
            assert_shows(frame, index);
        }
    }
}

#[test]
fn live_video_does_not_wait_for_the_next_frame() {
    for codec in VIDEO.into_iter().filter(|codec| has(*codec)) {
        let (sender, mut encoder) = live(codec);
        let (packets, received): (_, UnboundedReceiver<Packet>) = unbounded();
        let mut decoder = codec::decode_video(codec, received);
        for index in 0..5 {
            sender.unbounded_send(frame(index, SIZE)).unwrap();
            let start = Instant::now();
            let packet = wait(encoder.try_next(), SOON).map(|packet| packet.unwrap().unwrap());
            let encoded = start.elapsed();
            let frame = packet.and_then(|packet| {
                assert_eq!(packet.timestamp(), time(index));
                packets.unbounded_send(packet).unwrap();
                wait(decoder.try_next(), SOON).map(|frame| frame.unwrap().unwrap())
            });
            println!(
                "{codec:?} {index}: {encoded:?}, then {:?}",
                start.elapsed() - encoded
            );
            let Some(frame) = frame else {
                // Others may hold frames back, which only costs time.
                if cfg!(target_os = "linux") {
                    panic!("{codec:?} waits for another frame");
                }
                break;
            };
            assert_shows(&frame, index);
        }
    }
}

#[test]
fn a_video_is_upright_and_even() {
    for codec in VIDEO.into_iter().filter(|codec| has(*codec)) {
        println!("{codec:?}");
        let frames = (0..3).map(|index| frame(index, (321, 241)).with_rotation(Rotation::Quarter));
        let frames = decode(codec, encode(options(codec), frames.collect()));
        assert_eq!(frames.len(), 3);
        for (index, frame) in frames.iter().enumerate() {
            assert_eq!(frame.size(), PhysicalSize::new(240, 320));
            // The left half is on top once it was turned clockwise.
            let [left, right] = colors(index);
            assert_color(frame, (120, 80), left);
            assert_color(frame, (120, 240), right);
        }
    }
}

#[test]
fn the_size_may_change() {
    for codec in VIDEO.into_iter().filter(|codec| has(*codec)) {
        println!("{codec:?}");
        let sizes = [(320, 240), (320, 240), (320, 240), (192, 256), (192, 256)];
        let film: Vec<_> = sizes.iter().enumerate().collect();
        let encode_part = |part: &[(usize, &(u32, u32))]| {
            let film = part.iter().map(|(index, size)| frame(*index, **size));
            encode(options(codec), film.collect())
        };
        let packets = [encode_part(&film[..3]), encode_part(&film[3..])].concat();
        let frames = decode(codec, packets);
        assert_eq!(frames.len(), sizes.len());
        for (index, (frame, size)) in frames.iter().zip(sizes).enumerate() {
            assert_eq!(frame.size(), PhysicalSize::new(size.0, size.1));
            assert_eq!(frame.timestamp(), time(index));
            assert_shows(frame, index);
        }
    }
}

#[test]
fn a_video_keeps_its_size() {
    for codec in VIDEO.into_iter().filter(|codec| has(*codec)) {
        println!("{codec:?}");
        let sizes = [(320, 240), (160, 120), (639, 481)];
        let film = sizes.iter().enumerate();
        let film = film.map(|(index, size)| frame(index, *size)).collect();
        let packets = encode(options(codec), film);
        assert!(!packets[1].is_key() && !packets[2].is_key());
        let frames = decode(codec, packets);
        assert_eq!(frames.len(), sizes.len());
        for (index, frame) in frames.iter().enumerate() {
            assert_eq!(frame.size(), PhysicalSize::new(320, 240));
            assert_shows(frame, index);
        }
    }
}

#[test]
fn a_video_goes_on_after_a_damaged_packet() {
    for codec in VIDEO.into_iter().filter(|codec| has(*codec)) {
        println!("{codec:?}");
        let every = options(codec).key_frame_interval(Duration::from_millis(STEP * 6));
        let mut packets = encode(every, film(18));
        let damaged = &packets[3];
        let mut data = damaged.data().to_vec();
        // The headers stay, or it would be another kind of packet.
        for byte in data.iter_mut().skip(12) {
            *byte = !*byte;
        }
        packets[3] = Packet::new(data, damaged.timestamp());
        let mut decoder = codec::decode_video(codec, codec::from_iter(packets));
        let mut frames = Vec::new();
        let end = loop {
            let next = wait(decoder.try_next(), PATIENCE).expect("it takes too long");
            let Ok(Some(frame)) = next else {
                break next.map(drop);
            };
            frames.push(frame);
        };
        // Some decoders notice nothing.
        assert_eq!(end.is_err(), decoder.lost() > 0, "{end:?}");
        // What the damaged one looks like is up to the decoder.
        for index in [0, 1, 17] {
            let frame = frames.iter().find(|frame| frame.timestamp() == time(index));
            assert_shows(frame.expect("the frame"), index);
        }
    }
}

/// Encoders and decoders that stop in the middle of their work.
#[test]
fn a_dropped_codec_stops() {
    for codec in VIDEO.into_iter().filter(|codec| has(*codec)) {
        println!("{codec:?}");
        let packets = encode(options(codec), film(12));
        let mut encoder = codec::encode_video(options(codec), codec::from_iter(film(12)));
        soon(encoder.try_next()).unwrap();
        let mut decoder: VideoDecoder = codec::decode_video(codec, codec::from_iter(packets));
        let frame = soon(decoder.try_next()).unwrap();
        let start = Instant::now();
        drop(encoder);
        drop(decoder);
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "{:?}",
            start.elapsed()
        );
        // The frame outlives its decoder.
        thread::sleep(Duration::from_millis(100));
        assert_shows(&frame, 0);
        // One that never got to work.
        drop(codec::encode_video(
            options(codec),
            codec::from_iter(film(1)),
        ));
    }
}

const RATE: u32 = 48_000;

/// A second of 440 Hz on the left and 1000 Hz on the right, in pieces of 10
/// milliseconds.
fn tones() -> Vec<AudioBuffer> {
    let sample = |index: u32, pitch: f32| 0.5 * (index as f32 / RATE as f32 * pitch * TAU).sin();
    let samples: Vec<f32> = (0..RATE)
        .flat_map(|index| [sample(index, 440.), sample(index, 1000.)])
        .collect();
    let pieces = samples.chunks(960).enumerate();
    pieces
        .map(|(index, piece)| {
            let buffer = AudioBuffer::new(piece, RATE, 2).unwrap();
            buffer.with_timestamp(Duration::from_millis(FIRST + 10 * index as u64))
        })
        .collect()
}

/// How loud `pitch` is in a channel: 1 for a full wave.
fn loudness(samples: &[f32], rate: u32, pitch: f32) -> f32 {
    let (mut sine, mut cosine) = (0., 0.);
    for (index, sample) in samples.iter().enumerate() {
        let angle = index as f32 / rate as f32 * pitch * TAU;
        sine += sample * angle.sin();
        cosine += sample * angle.cos();
    }
    f32::hypot(sine, cosine) * 2. / samples.len() as f32
}

fn listen(format: impl Into<AudioFormat>, packets: Vec<Packet>) -> Vec<AudioBuffer> {
    let mut decoder = codec::decode_audio(format, codec::from_iter(packets));
    let mut sound = Vec::new();
    while let Some(buffer) = soon(decoder.try_next()) {
        sound.push(buffer);
    }
    sound
}

/// The samples of one channel.
fn channel(sound: &[AudioBuffer], channel: usize) -> Vec<f32> {
    let samples = sound.iter().flat_map(|buffer| {
        let step = buffer.channels().into();
        buffer.samples().iter().skip(channel).step_by(step)
    });
    samples.copied().collect()
}

#[test]
fn a_sound_comes_back() {
    let codecs = [AudioCodec::Aac, AudioCodec::Opus];
    for codec in codecs.into_iter().filter(|codec| has(*codec)) {
        println!("{codec:?}");
        let options = AudioOptions::new(codec).bitrate(192_000);
        let mut encoder = codec::encode_audio(options, codec::from_iter(tones()));
        let mut packets = Vec::new();
        while let Some(packet) = soon(encoder.try_next()) {
            packets.push(packet);
        }
        let start = Duration::from_millis(FIRST);
        let times: Vec<_> = packets.iter().map(Packet::timestamp).collect();
        assert!(
            times[0].abs_diff(start) < Duration::from_millis(60),
            "{times:?}"
        );
        assert!(times.is_sorted_by(|one, next| one < next), "{times:?}");
        let last = *times.last().unwrap() - start;
        assert!((900..1100).contains(&last.as_millis()), "{times:?}");

        let sound = listen(codec, packets);
        let first = &sound[0];
        assert_eq!((first.sample_rate(), first.channels()), (RATE, 2));
        assert!(first.timestamp().abs_diff(start) < Duration::from_millis(60));
        let mut next = first.timestamp();
        for buffer in &sound {
            let gap = buffer.timestamp().abs_diff(next);
            assert!(gap < Duration::from_millis(2), "{gap:?} at {next:?}");
            next = buffer.timestamp() + buffer.duration();
        }
        let [left, right] = [0, 1].map(|index| channel(&sound, index));
        assert!((45_000..53_000).contains(&left.len()), "{}", left.len());
        // Away from the ends, which are silent.
        let [left, right] = [&left, &right].map(|channel| &channel[12_000..36_000]);
        for (samples, pitch, other) in [(left, 440., 1000.), (right, 1000., 440.)] {
            let wanted = loudness(samples, RATE, pitch);
            assert!((0.4..0.6).contains(&wanted), "{pitch} Hz: {wanted}");
            assert!(loudness(samples, RATE, other) < 0.05);
        }
    }
}

#[test]
fn a_sound_may_change() {
    if !has(AudioCodec::Aac) {
        return;
    }
    let sound = |rate: u32, channels: u16, second: u64| {
        let samples = (0..rate).flat_map(|index| {
            let sample = 0.5 * (index as f32 / rate as f32 * 440. * TAU).sin();
            std::iter::repeat_n(sample, channels.into())
        });
        let buffer = AudioBuffer::new(samples.collect::<Vec<_>>(), rate, channels).unwrap();
        buffer.with_timestamp(Duration::from_secs(second))
    };
    let sounds = [
        sound(48_000, 2, 0),
        sound(24_000, 2, 1),
        sound(24_000, 1, 2),
    ];
    let mut encoder = codec::encode_audio(AudioCodec::Aac, codec::from_iter(sounds));
    let mut packets = Vec::new();
    while let Some(packet) = soon(encoder.try_next()) {
        packets.push(packet);
    }
    let heard = listen(AudioCodec::Aac, packets);
    for kind in [(48_000, 2), (24_000, 2), (24_000, 1)] {
        let is_it = |sound: &&AudioBuffer| (sound.sample_rate(), sound.channels()) == kind;
        let part: Vec<_> = heard.iter().filter(is_it).cloned().collect();
        let samples = channel(&part, 0);
        let rate = kind.0 as usize;
        assert!(samples.len() > rate * 9 / 10, "{kind:?}: {}", samples.len());
        let loudness = loudness(&samples[rate / 4..rate * 3 / 4], kind.0, 440.);
        assert!((0.4..0.6).contains(&loudness), "{kind:?}: {loudness}");
    }
}

/// The packets of a file in `media/`: for each its time in milliseconds and its
/// length, in 32 bits, and the bytes.
fn packets(mut file: &[u8]) -> Vec<Packet> {
    let mut packets = Vec::new();
    while let Some((header, rest)) = file.split_first_chunk::<8>() {
        let [time, length] =
            [0, 4].map(|start| u32::from_le_bytes([0, 1, 2, 3].map(|byte| header[start + byte])));
        let (data, rest) = rest.split_at(length as usize);
        packets.push(Packet::new(data, Duration::from_millis(time.into())));
        file = rest;
    }
    packets
}

/// `x264` made it with two B-frames in a row.
#[test]
fn frames_come_in_the_order_in_which_they_are_shown() {
    if !soon(codec::can_decode(VideoCodec::H264)) {
        println!("this system does not decode H.264");
        return;
    }
    let packets = packets(include_bytes!("media/reordered.h264"));
    assert!(!packets.is_sorted_by_key(Packet::timestamp));
    let frames = decode(VideoCodec::H264, packets);
    assert_eq!(frames.len(), 12);
    for (index, frame) in frames.iter().enumerate() {
        assert_eq!(frame.timestamp(), time(index) - time(0));
        assert_shows(frame, index);
    }
}

/// Splits an H.264 packet in front of its picture.
fn split_headers(packet: &Packet) -> (Packet, Packet) {
    let data = packet.data();
    let picture = data
        .windows(4)
        .position(|window| window[..3] == [0, 0, 1] && window[3] & 0x1f == 5)
        .expect("a key frame");
    let part = |data: &[u8]| Packet::new(data, packet.timestamp());
    (part(&data[..picture]), part(&data[picture..]))
}

#[test]
fn headers_may_come_in_a_packet_of_their_own() {
    if !has(VideoCodec::H264) {
        return;
    }
    // Only key frames, of which only the first has headers.
    let options = options(VideoCodec::H264).key_frame_interval(Duration::ZERO);
    let packets = encode(options, film(4));
    let mut split = Vec::new();
    for (index, packet) in packets.iter().enumerate() {
        let (headers, picture) = split_headers(packet);
        if index == 0 {
            split.push(headers);
        }
        split.push(picture);
    }
    let frames = decode(VideoCodec::H264, split);
    assert_eq!(frames.len(), 4);
    for (index, frame) in frames.iter().enumerate() {
        assert_shows(frame, index);
    }
}

/// A quiet 440 Hz with one channel, as other programs compressed it.
#[test]
fn sound_from_files_is_heard() {
    let mut flac = packets(include_bytes!("media/tone.flac"));
    let start = flac.remove(0);
    let flac_format = AudioFormat::new(AudioCodec::Flac).description(start.data());
    let mp3 = packets(include_bytes!("media/tone.mp3"));
    let files = [
        (AudioCodec::Mp3, AudioCodec::Mp3.into(), mp3, 1152 * 20),
        (AudioCodec::Flac, flac_format, flac, 1152 * 8),
    ];
    for (codec, format, packets, wanted) in files {
        if !soon(codec::can_decode(codec)) {
            println!("this system does not decode {codec:?}");
            continue;
        }
        println!("{codec:?}");
        let sound = listen(format, packets);
        assert_eq!((sound[0].sample_rate(), sound[0].channels()), (RATE, 1));
        assert!(sound[0].timestamp() < Duration::from_millis(60));
        let samples = channel(&sound, 0);
        assert!(
            samples.len().abs_diff(wanted) <= 1152 * 2,
            "{}",
            samples.len()
        );
        let middle = &samples[2000..samples.len() - 2000];
        let heard = loudness(middle, RATE, 440.);
        assert!((0.45..0.55).contains(&heard), "{heard}");
    }
}
