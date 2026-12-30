//! Every codec of the system, there and back: a second of a drawn film and a
//! second of a tone are compressed, decompressed and compared with what went in.
//! It needs no camera, no microphone and no file.
use std::{cell::OnceCell, f32::consts::TAU, time::Duration};

use incular::{
    codec::{self, AudioBuffer, AudioCodec, Codec, VideoCodec},
    device::DeviceError,
    prelude::*,
    video::{PhysicalSize, RgbLayout, VideoFrame, VideoTexture, VideoView},
};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const CODECS: [(&str, Codec); 9] = [
    ("H.264", Codec::Video(VideoCodec::H264)),
    ("H.265", Codec::Video(VideoCodec::H265)),
    ("VP8", Codec::Video(VideoCodec::Vp8)),
    ("VP9", Codec::Video(VideoCodec::Vp9)),
    ("AV1", Codec::Video(VideoCodec::Av1)),
    ("AAC", Codec::Audio(AudioCodec::Aac)),
    ("Opus", Codec::Audio(AudioCodec::Opus)),
    ("MP3", Codec::Audio(AudioCodec::Mp3)),
    ("FLAC", Codec::Audio(AudioCodec::Flac)),
];

const FRAMES: u32 = 30;
const SIZE: PhysicalSize = PhysicalSize::new(320, 180);
const RATE: u32 = 48_000;
/// Waves in the second of sound.
const WAVES: u32 = 440;

/// What became of a codec: a word, its color, and more about it.
type Verdict = (&'static str, Color, String);

struct Line {
    name: &'static str,
    codec: Codec,
    /// The newest frame that came back.
    screen: VideoTexture,
    verdict: Signal<Verdict>,
}

fn main() {
    let lines = CODECS.map(|(name, codec)| Line {
        name,
        codec,
        screen: VideoTexture::new(),
        verdict: Signal::new(("Running", ui::AMBER, String::new())),
    });
    let started = OnceCell::new();

    let mut options = WindowOptions::new("Codecs");
    options.initial_logical_size = Size::new(960.0, 620.0);
    let app = Application::new_with_options(options, move |cx| {
        started.get_or_init(|| lines.iter().for_each(|line| start(cx, line)));
        let ui = Ui::new(cx);
        let (video, sound) = lines.split_at(5);
        ui.page(
            "Codecs",
            "What the system encodes and decodes, tried out.",
            [ui.pair(
                ui.section(
                    "Video",
                    "The pictures have been compressed and decompressed.",
                    ui.stack(video.iter().map(|line| row(&ui, line))),
                ),
                ui.section(
                    "Sound",
                    "A tone goes the same way.",
                    ui.stack(sound.iter().map(|line| row(&ui, line))),
                ),
            )],
        )
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native codec application");
}

fn row(ui: &Ui, line: &Line) -> Widget {
    let (word, color, note) = line.verdict.get();
    let text = Column::new([ui.strong(line.name), ui.muted(note)])
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Start);
    let mut parts = vec![Expanded::new(text).into(), ui.tag(word, color)];
    if matches!(line.codec, Codec::Video(_)) {
        let picture = SizedBox::new()
            .width(96.0)
            .height(54.0)
            .child(ColoredBox::new(ui.canvas, VideoView::new(&line.screen)));
        parts.insert(0, ClipRRect::new(4.0, picture).into());
    }
    Row::new(parts).spacing(12.0).into()
}

fn start(cx: &BuildContext, line: &Line) {
    let verdict = line.verdict.clone();
    let name = line.name;
    cx.spawn_into(judge(line.codec, line.screen.clone()), move |result, _| {
        let result = match result {
            Ok(Ok(verdict)) => verdict,
            Ok(Err(error)) => ("Fails", ui::ROSE, error.to_string()),
            Err(error) => ("Fails", ui::ROSE, format!("{error:?}")),
        };
        static ALL: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let mut all = ALL.lock().unwrap();
        all.push(format!("{name}: {} ({})", result.0, result.2));
        if all.len() == CODECS.len() {
            incular_core::console_error!("error free verdicts: {}", all.join(" | "));
        }
        verdict.set(result);
    });
}

async fn judge(codec: Codec, screen: VideoTexture) -> Result<Verdict, DeviceError> {
    let decodes = codec::can_decode(codec).await?;
    let encodes = codec::can_encode(codec).await?;
    let missing = match (decodes, encodes) {
        (true, true) => None,
        (true, false) => Some(("Decodes", ui::BLUE, "No encoder here")),
        (false, true) => Some(("Encodes", ui::BLUE, "No decoder here")),
        (false, false) => Some(("Missing", ui::SLATE, "Not on this device")),
    };
    if let Some((word, color, note)) = missing {
        return Ok((word, color, note.to_owned()));
    }
    let (is_good, note) = match codec {
        Codec::Video(codec) => film(codec, &screen).await?,
        Codec::Audio(codec) => tone(codec).await?,
    };
    Ok(if is_good {
        ("Works", ui::GREEN, note)
    } else {
        ("Wrong", ui::ROSE, note)
    })
}

/// Frame `index` of a film: a white bar that crosses four fields.
fn draw(index: u32) -> VideoFrame {
    const FIELDS: [[u8; 3]; 4] = [[200, 45, 60], [40, 150, 80], [43, 98, 227], [230, 170, 40]];
    let bar = index * 10..index * 10 + 20;
    let row = (0..SIZE.width).flat_map(|x| {
        let [red, green, blue] = match x {
            x if bar.contains(&x) => [255; 3],
            x => FIELDS[(x * 4 / SIZE.width) as usize],
        };
        [red, green, blue, 255]
    });
    let pixels = row.collect::<Vec<u8>>().repeat(SIZE.height as usize);
    VideoFrame::from_rgb(RgbLayout::Rgba, SIZE, pixels)
        .expect("four bytes for each pixel")
        .with_timestamp(Duration::from_secs(1) * index / 30)
}

async fn film(codec: VideoCodec, screen: &VideoTexture) -> Result<(bool, String), DeviceError> {
    let mut encoder = codec::encode_video(codec, codec::from_iter((0..FRAMES).map(draw)));
    let mut packets = Vec::new();
    while let Some(packet) = encoder.try_next().await? {
        packets.push(packet);
    }
    let bytes: usize = packets.iter().map(|packet| packet.data().len()).sum();

    let mut decoder = codec::decode_video(codec, codec::from_iter(packets));
    let (mut count, mut last) = (0, None);
    while let Some(frame) = decoder.try_next().await? {
        count += 1;
        screen.show(frame.clone());
        last = Some(frame);
        // Slow enough to see.
        incular::runtime::sleep(Duration::from_millis(16)).await;
    }
    let mut note = format!("{count} of {FRAMES} frames, {} KB", bytes.div_ceil(1024));
    let Some(last) = last else {
        return Ok((false, note));
    };
    let mut is_good = count == FRAMES && last.size() == SIZE;
    match last.read().await {
        Ok(pixels) => {
            let drawn = draw(FRAMES - 1).read().await?.to_rgba();
            let pairs = drawn.iter().zip(pixels.to_rgba());
            let sum: u64 = pairs
                .map(|(one, other)| u64::from(one.abs_diff(other)))
                .sum();
            let off = sum as f32 / drawn.len() as f32 / 2.55;
            is_good &= off < 5.0;
            note += &format!(", colors {off:.1}% off");
        }
        // Only the GPU sees some frames.
        Err(DeviceError::Unsupported) => {}
        Err(error) => return Err(error),
    }
    Ok((is_good, note))
}

async fn tone(codec: AudioCodec) -> Result<(bool, String), DeviceError> {
    let wave = |index: u32| (TAU * (index * WAVES % RATE) as f32 / RATE as f32).sin() / 2.0;
    // As a microphone gives it: a hundredth of a second at a time.
    let pieces = (0..100).map(move |piece| {
        let samples: Vec<f32> = (piece * RATE / 100..(piece + 1) * RATE / 100)
            .map(wave)
            .collect();
        AudioBuffer::new(samples, RATE, 1)
            .expect("one channel")
            .with_timestamp(Duration::from_millis(10) * piece)
    });
    let packets = codec::encode_audio(codec, codec::from_iter(pieces));
    let mut sound = codec::decode_audio(codec, packets);
    let (mut time, mut waves, mut was_high) = (Duration::ZERO, 0, false);
    while let Some(buffer) = sound.try_next().await? {
        time += buffer.duration();
        for sample in buffer.samples().iter().step_by(buffer.channels().into()) {
            // Waves of half the height count, noise around zero does not.
            if !was_high && *sample > 0.25 {
                waves += 1;
            }
            was_high = *sample > if was_high { -0.25 } else { 0.25 };
        }
    }
    // The first and last few may go where the codec starts and ends.
    let is_good = (WAVES - 20..=WAVES + 2).contains(&waves);
    let note = format!("{:.2} s with {waves} of {WAVES} waves", time.as_secs_f32());
    Ok((is_good, note))
}
