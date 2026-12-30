//! What an app does with the codecs, with a test's codecs in their place.

use futures_core::Stream;
use incular_codec::{
    self as codec, AudioBuffer, AudioCodec, AudioOptions, Codec, Packet, TestCodecs, VideoCodec,
    VideoFormat, VideoOptions,
};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_video::{RgbLayout, Rotation, VideoFrame};
use pollster::block_on;
use std::{
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

/// A frame of one gray at `time` milliseconds.
fn gray(gray: u8, size: (u32, u32), time: u64) -> VideoFrame {
    let size = PhysicalSize::new(size.0, size.1);
    let pixels = [gray, gray, gray, 255].repeat((size.width * size.height) as usize);
    let frame = VideoFrame::from_rgb(RgbLayout::Rgba, size, pixels).unwrap();
    frame.with_timestamp(Duration::from_millis(time))
}

/// One frame every half second, each lighter than the last.
fn film(count: u8) -> Vec<VideoFrame> {
    let frames = 0..count;
    frames
        .map(|index| gray(index, (4, 2), 500 * u64::from(index)))
        .collect()
}

fn encode(options: impl Into<VideoOptions>, frames: Vec<VideoFrame>) -> Vec<Packet> {
    block_on(async {
        let mut packets = codec::encode_video(options, codec::from_iter(frames));
        let mut all = Vec::new();
        while let Some(packet) = packets.try_next().await.unwrap() {
            all.push(packet);
        }
        all
    })
}

fn keys(packets: &[Packet]) -> Vec<bool> {
    packets.iter().map(Packet::is_key).collect()
}

/// The first gray of the next frame.
fn next_gray(frames: &mut codec::VideoDecoder) -> Option<u8> {
    let frame = block_on(frames.try_next()).unwrap()?;
    Some(block_on(frame.read()).unwrap().to_rgba()[0])
}

/// Counts what is taken from a list, and lives as long as the reader keeps it.
struct Counted<T>(std::vec::IntoIter<T>, Arc<AtomicUsize>);

impl<T> Counted<T> {
    fn new(items: Vec<T>) -> (Self, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        (Self(items.into_iter(), count.clone()), count)
    }
}

impl<T: Unpin> Stream for Counted<T> {
    type Item = T;

    fn poll_next(mut self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<Option<T>> {
        self.1.fetch_add(1, Ordering::Relaxed);
        Poll::Ready(self.0.next())
    }
}

#[test]
fn a_video_comes_back() {
    let _codecs = TestCodecs::new();
    let sideways = gray(7, (4, 2), 0).with_rotation(Rotation::Quarter);
    let packets = codec::encode_video(VideoCodec::Vp9, codec::from_iter([sideways]));
    let mut frames = codec::decode_video(VideoCodec::Vp9, packets);
    let frame = block_on(frames.try_next()).unwrap().unwrap();
    assert_eq!(frame.size(), PhysicalSize::new(2, 4));
    assert!(block_on(frames.try_next()).unwrap().is_none());
    assert!(block_on(frames.try_next()).unwrap().is_none());

    let packets = codec::encode_video(VideoCodec::H264, codec::from_iter(film(5)));
    let mut frames = codec::decode_video(VideoCodec::H264, packets);
    for index in 0..5 {
        let frame = block_on(frames.try_next()).unwrap().unwrap();
        assert_eq!(frame.timestamp(), Duration::from_millis(500 * index));
        assert_eq!(block_on(frame.read()).unwrap().to_rgba()[0], index as u8);
    }
    assert!(block_on(frames.try_next()).unwrap().is_none());
}

#[test]
fn a_sound_comes_back() {
    let _codecs = TestCodecs::new();
    for codec in [AudioCodec::Aac, AudioCodec::Opus] {
        let sound = |time| {
            let buffer = AudioBuffer::new(vec![0.5, -0.5, 0.25, 0.], 48_000, 2).unwrap();
            buffer.with_timestamp(Duration::from_millis(time))
        };
        let nothing = AudioBuffer::new(Vec::new(), 48_000, 2).unwrap();
        let input = codec::from_iter([sound(0), nothing, sound(20)]);
        let mut sounds = codec::decode_audio(codec, codec::encode_audio(codec, input));
        assert_eq!(block_on(sounds.try_next()), Ok(Some(sound(0))));
        assert_eq!(block_on(sounds.try_next()), Ok(Some(sound(20))));
        assert_eq!(block_on(sounds.try_next()), Ok(None));
    }
}

#[test]
fn a_new_kind_of_sound_starts_a_new_encoder() {
    let _codecs = TestCodecs::new();
    let sounds = [(48_000, 2), (48_000, 1), (24_000, 1)];
    let sounds = sounds.map(|(rate, channels)| AudioBuffer::new([0., 0.], rate, channels).unwrap());
    let packets = codec::encode_audio(AudioCodec::Opus, codec::from_iter(sounds.clone()));
    let mut back = codec::decode_audio(AudioCodec::Opus, packets);
    for sound in sounds {
        assert_eq!(block_on(back.try_next()), Ok(Some(sound)));
    }
}

#[test]
fn an_error_of_the_input_comes_out() {
    let _codecs = TestCodecs::new();
    let frames = [
        Ok(gray(1, (2, 2), 0)),
        Err(DeviceError::Unavailable),
        Ok(gray(2, (2, 2), 1)),
    ];
    let packets = codec::encode_video(VideoCodec::H264, codec::from_iter(frames));
    let mut frames = codec::decode_video(VideoCodec::H264, packets);
    assert!(block_on(frames.try_next()).unwrap().is_some());
    assert_eq!(
        block_on(frames.try_next()).map(drop),
        Err(DeviceError::Unavailable)
    );
    assert!(block_on(frames.try_next()).unwrap().is_none());
}

#[test]
fn inputs_are_taken_only_for_a_reader() {
    let _codecs = TestCodecs::new();
    let (frames, taken) = Counted::new(film(100));
    let packets = codec::encode_video(VideoCodec::H264, frames);
    let mut frames = codec::decode_video(VideoCodec::H264, packets);
    assert_eq!(taken.load(Ordering::Relaxed), 0);
    for read in 1..5 {
        next_gray(&mut frames).unwrap();
        assert!((read..=read + 6).contains(&taken.load(Ordering::Relaxed)));
    }

    // The input goes with the reader.
    assert_eq!(Arc::strong_count(&taken), 2);
    drop(frames);
    assert_eq!(Arc::strong_count(&taken), 1);
}

#[test]
fn a_viewer_who_joins_waits_for_a_key_frame() {
    let _codecs = TestCodecs::new();
    let packets = encode(VideoCodec::H265, film(7));
    assert_eq!(
        keys(&packets),
        [true, false, false, false, true, false, false]
    );
    let late = packets[1..].to_vec();
    let mut frames = codec::decode_video(VideoCodec::H265, codec::from_iter(late));
    assert_eq!(next_gray(&mut frames), Some(4));
    assert_eq!(next_gray(&mut frames), Some(5));

    let mut nothing =
        codec::decode_video(VideoCodec::H265, codec::from_iter(packets[1..4].to_vec()));
    assert_eq!(next_gray(&mut nothing), None);
}

#[test]
fn key_frames_come_as_often_as_asked() {
    let _codecs = TestCodecs::new();
    let every = |time| VideoOptions::new(VideoCodec::Av1).key_frame_interval(time);
    let packets = encode(every(Duration::from_secs(1)), film(5));
    assert_eq!(keys(&packets), [true, false, true, false, true]);
    assert_eq!(keys(&encode(every(Duration::ZERO), film(3))), [true; 3]);

    let mut packets = codec::encode_video(every(Duration::MAX), codec::from_iter(film(4)));
    let mut is_key = || block_on(packets.try_next()).unwrap().unwrap().is_key();
    assert!(is_key());
    assert!(!is_key());
    packets.request_key_frame();
    let mut is_key = || block_on(packets.try_next()).unwrap().unwrap().is_key();
    assert!(is_key());
    assert!(!is_key());
}

#[test]
fn the_size_may_change() {
    let _codecs = TestCodecs::new();
    let small = [gray(1, (4, 2), 0), gray(2, (4, 2), 10)];
    let large = [gray(3, (6, 4), 20), gray(4, (6, 4), 30)];
    let packets = [
        encode(VideoCodec::Vp8, small.to_vec()),
        encode(VideoCodec::Vp8, large.to_vec()),
    ]
    .concat();
    assert_eq!(keys(&packets), [true, false, true, false]);
    let mut frames = codec::decode_video(VideoCodec::Vp8, codec::from_iter(packets));
    for (width, height) in [(4, 2), (4, 2), (6, 4), (6, 4)] {
        let frame = block_on(frames.try_next()).unwrap().unwrap();
        assert_eq!(frame.size(), PhysicalSize::new(width, height));
    }
}

#[test]
fn a_video_keeps_its_size() {
    let _codecs = TestCodecs::new();
    let sizes = |options, frames: Vec<VideoFrame>| {
        let packets = encode(options, frames);
        let is_key = keys(&packets);
        let mut frames = codec::decode_video(VideoCodec::H264, codec::from_iter(packets));
        let sizes: Vec<(u32, u32)> = std::iter::from_fn(|| block_on(frames.try_next()).unwrap())
            .map(|frame| (frame.size().width, frame.size().height))
            .collect();
        (sizes, is_key)
    };
    // A camera that zooms.
    let options = VideoOptions::new(VideoCodec::H264);
    let zoomed = [(64, 32), (60, 30), (33, 17)].map(|size| gray(200, size, 0));
    let (all, is_key) = sizes(options.clone(), zoomed.to_vec());
    assert_eq!(all, [(64, 32); 3]);
    assert_eq!(is_key, [true, false, false]);
    let (all, _) = sizes(options.clone().size(21, 11), zoomed.to_vec());
    assert_eq!(all, [(20, 10); 3]);
    let mut nothing = codec::encode_video(options.size(1, 9), codec::from_iter(zoomed));
    assert!(block_on(nothing.try_next()).is_err());

    // It fits in the middle.
    let frames = vec![gray(0, (16, 8), 0), gray(255, (8, 8), 1)];
    let packets = codec::encode_video(VideoCodec::H264, codec::from_iter(frames));
    let mut frames = codec::decode_video(VideoCodec::H264, packets);
    next_gray(&mut frames);
    let frame = block_on(frames.try_next()).unwrap().unwrap();
    let rgba = block_on(frame.read()).unwrap().to_rgba();
    assert_eq!((rgba[0], rgba[8 * 4], rgba[15 * 4]), (0, 255, 0));
}

#[test]
fn a_damaged_packet_costs_some_frames() {
    let _codecs = TestCodecs::new();
    let mut packets = encode(VideoCodec::H264, film(9));
    let noise = |time| Packet::new([1, 2, 3], Duration::from_millis(time));
    packets[2] = noise(1_000);
    let mut frames = codec::decode_video(VideoCodec::H264, codec::from_iter(packets));
    let mut grays = Vec::new();
    // Nobody may take it for a whole video.
    let end = loop {
        match block_on(frames.try_next()) {
            Ok(Some(frame)) => grays.push(block_on(frame.read()).unwrap().to_rgba()[0]),
            Ok(None) => break None,
            Err(error) => break Some(error),
        }
    };
    assert!(matches!(end, Some(DeviceError::Platform { .. })), "{end:?}");
    assert!(block_on(frames.try_next()).unwrap().is_none());
    // The next key frame is the fifth. Those in the codec with it may go too.
    assert!(grays.starts_with(&[0, 1]) && grays.ends_with(&[8]), "{grays:?}");
    assert!(!grays.contains(&2) && !grays.contains(&3), "{grays:?}");
    assert_eq!(frames.lost(), 1);

    let sound = AudioBuffer::new([0.5; 960], 48_000, 1).unwrap();
    let mut packets = codec::encode_audio(AudioCodec::Aac, codec::from_iter([sound]));
    let good = block_on(packets.try_next()).unwrap().unwrap();
    let packets = [good.clone(), noise(20), good.clone(), good];
    let mut sounds = codec::decode_audio(AudioCodec::Aac, codec::from_iter(packets));
    let count = std::iter::from_fn(|| block_on(sounds.try_next()).ok()?).count();
    assert_eq!((count, sounds.lost()), (3, 1));
}

#[test]
fn a_recording_ends_with_its_last_frame() {
    let _codecs = TestCodecs::new();
    let (frames, taken) = Counted::new(film(100));
    let mut packets = codec::encode_video(VideoCodec::H264, frames);
    assert!(block_on(packets.try_next()).unwrap().is_some());
    packets.finish();
    assert_eq!(Arc::strong_count(&taken), 1);
    let rest = std::iter::from_fn(|| block_on(packets.try_next()).unwrap()).count();
    assert_eq!(rest + 1, taken.load(Ordering::Relaxed));
}

#[test]
fn a_muted_microphone_leaves_a_gap() {
    let _codecs = TestCodecs::new();
    let sound = |time| {
        let buffer = AudioBuffer::new([0.5; 480], 48_000, 1).unwrap();
        buffer.with_timestamp(Duration::from_millis(time))
    };
    let heard = |times: &[u64]| {
        let sounds: Vec<AudioBuffer> = times.iter().map(|time| sound(*time)).collect();
        let packets = codec::encode_audio(AudioCodec::Opus, codec::from_iter(sounds));
        let mut sounds = codec::decode_audio(AudioCodec::Opus, packets);
        std::iter::from_fn(|| block_on(sounds.try_next()).unwrap())
            .map(|sound| {
                let is_loud = sound.samples()[0] > 0.;
                let [time, length] = [sound.timestamp(), sound.duration()];
                (time.as_millis(), length.as_millis(), is_loud)
            })
            .collect::<Vec<_>>()
    };
    let loud = |time| (time, 10, true);
    // Small ones are only the clock, and so are times that stand still.
    assert_eq!(heard(&[0, 40, 0]), [loud(0), loud(40), loud(0)]);
    assert_eq!(
        heard(&[0, 10, 520, 530]),
        [
            loud(0),
            loud(10),
            (20, 500, false),
            loud(520),
            loud(530)
        ]
    );
    // Nobody wants an hour of silence.
    assert_eq!(heard(&[0, 3_600_000]), [loud(0), loud(3_600_000)]);
}

#[test]
fn a_line_is_no_video() {
    let _codecs = TestCodecs::new();
    let line = codec::from_iter([gray(1, (8, 1), 0)]);
    let mut packets = codec::encode_video(VideoCodec::H264, line);
    assert!(matches!(
        block_on(packets.try_next()),
        Err(DeviceError::Platform { .. })
    ));
}

#[test]
fn a_system_may_lack_codecs() {
    let _codecs = TestCodecs::only([VideoCodec::H264.into(), AudioCodec::Mp3.into()]);
    let decodes = |codec: Codec| block_on(codec::can_decode(codec)).unwrap();
    let encodes = |codec: Codec| block_on(codec::can_encode(codec)).unwrap();
    assert!(decodes(VideoCodec::H264.into()) && encodes(VideoCodec::H264.into()));
    assert!(!decodes(VideoCodec::Av1.into()) && !encodes(VideoCodec::Av1.into()));
    // No system encodes MP3 here.
    assert!(decodes(AudioCodec::Mp3.into()) && !encodes(AudioCodec::Mp3.into()));

    let mut packets = codec::encode_video(VideoCodec::Av1, codec::from_iter(film(1)));
    assert_eq!(block_on(packets.try_next()), Err(DeviceError::Unsupported));
    assert_eq!(block_on(packets.try_next()), Ok(None));
}

#[test]
fn a_refusal_reaches_the_app() {
    let _broken = codec::fake(|request| {
        let is_expected = request.is_encoder() && request.codec() == VideoCodec::H264.into();
        request.fail(if is_expected {
            DeviceError::Busy
        } else {
            DeviceError::Unavailable
        });
    });
    assert_eq!(
        block_on(codec::can_encode(VideoCodec::H264)),
        Err(DeviceError::Busy)
    );
    assert_eq!(
        block_on(codec::can_decode(VideoCodec::H264)),
        Err(DeviceError::Unavailable)
    );
    let mut packets = codec::encode_video(VideoCodec::H264, codec::from_iter(film(2)));
    assert_eq!(block_on(packets.try_next()), Err(DeviceError::Busy));
    assert_eq!(block_on(packets.try_next()), Ok(None));
}

#[test]
fn sound_that_no_encoder_takes() {
    let _codecs = TestCodecs::new();
    let refused = |codec, rate, channels: u16| {
        let sound = AudioBuffer::new(vec![0.; channels.into()], rate, channels);
        let options = AudioOptions::new(codec).bitrate(32_000);
        let mut packets = codec::encode_audio(options, codec::from_iter(sound));
        block_on(packets.try_next()) == Err(DeviceError::Unsupported)
    };
    assert!(refused(AudioCodec::Opus, 44_100, 2));
    assert!(refused(AudioCodec::Aac, 44_101, 2));
    assert!(refused(AudioCodec::Aac, 48_000, 3));
    assert!(refused(AudioCodec::Mp3, 48_000, 2) && refused(AudioCodec::Flac, 48_000, 2));
    assert!(!refused(AudioCodec::Aac, 44_100, 1));
}

#[test]
fn what_cannot_be_read_is_an_error() {
    let _codecs = TestCodecs::new();
    let noise = || codec::from_iter([Packet::new([1, 2, 3], Duration::ZERO)]);
    for codec in [AudioCodec::Aac, AudioCodec::Mp3, AudioCodec::Flac] {
        let mut sound = codec::decode_audio(codec, noise());
        assert!(matches!(
            block_on(sound.try_next()),
            Err(DeviceError::Platform { .. })
        ));
        assert_eq!(block_on(sound.try_next()), Ok(None));
    }
    let format = VideoFormat::new(VideoCodec::H264).description([9, 9]);
    let mut frames = codec::decode_video(format, noise());
    assert!(matches!(
        block_on(frames.try_next()),
        Err(DeviceError::Platform { .. })
    ));
    // Without a description it may be the middle of a stream.
    let mut frames = codec::decode_video(VideoCodec::H264, noise());
    assert!(block_on(frames.try_next()).unwrap().is_none());
}

#[test]
fn sound_knows_how_long_it_is() {
    let second = AudioBuffer::new(vec![0.; 88_200], 44_100, 2).unwrap();
    assert_eq!(second.duration(), Duration::from_secs(1));
    assert!(AudioBuffer::new([0.; 3], 48_000, 2).is_none());
    assert!(AudioBuffer::new([0.; 2], 48_000, 0).is_none());
    assert!(AudioBuffer::new([0.; 2], 0, 2).is_none());
}

#[test]
fn streams_may_be_read_on_any_thread() {
    const fn is_send<T: Send>() {}
    is_send::<codec::VideoDecoder>();
    is_send::<codec::VideoEncoder>();
    is_send::<codec::AudioDecoder>();
    is_send::<codec::AudioEncoder>();
}
