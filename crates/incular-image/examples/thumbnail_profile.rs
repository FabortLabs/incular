//! Compare full decode + resize with a size-aware provider. See README.md
//! for the photo fixture and commands. File I/O is outside the timing loop.

use std::{error::Error, hint::black_box, time::Instant};

use incular_image::{
    ImageConfiguration, ImageLoadState, ImageProvider, ImageResizeOptions, MemoryImage, ResizeImage,
};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let source = MemoryImage::new(std::fs::read(args.next().ok_or("expected image path")?)?);
    let width = args.next().ok_or("expected physical width")?.parse()?;
    let mode = args.next().unwrap_or_else(|| "pair".into());
    let cfg = ImageConfiguration::empty();
    let options = ImageResizeOptions {
        width: Some(width),
        ..Default::default()
    };
    let variant = ResizeImage::new(source.clone(), Some(width), None);
    let modes: &[&str] = match mode.as_str() {
        "pair" => &["baseline", "variant"],
        "baseline" | "variant" | "original" | "warm-baseline" | "warm-variant" => &[&mode],
        _ => return Err("unknown profile mode".into()),
    };
    let mut samples = vec![Vec::new(); modes.len()];
    // Reverse the order on alternate rounds. Keep memory measurements
    // separate: VmHWM is a process high-water mark, not a per-call cost.
    for round in 0..19 {
        for step in 0..modes.len() {
            let i = (round + step) % modes.len();
            let start = Instant::now();
            let image = match modes[i] {
                "baseline" => options.resize(source.load()?, &cfg)?,
                "variant" => variant.load()?,
                "original" => source.load()?,
                warm => {
                    let stream = if warm == "warm-baseline" {
                        source.resolve(&cfg)
                    } else {
                        variant.resolve(&cfg)
                    };
                    let ImageLoadState::Ready(frame) = stream.state() else {
                        return Err("image not ready".into());
                    };
                    if warm == "warm-baseline" {
                        options.resize(frame, &cfg)?
                    } else {
                        frame
                    }
                }
            };
            black_box(&image);
            if round >= 2 {
                samples[i].push(start.elapsed());
            }
            if round == 0 {
                println!(
                    "{}: {}x{} ({} bytes)",
                    modes[i],
                    image.decoded().width(),
                    image.decoded().height(),
                    image.size_bytes()
                );
            }
        }
    }
    for (label, mut times) in modes.iter().zip(samples) {
        times.sort_unstable();
        println!("{label} median {:?} (17 samples)", times[times.len() / 2]);
    }
    if let Ok(status) = std::fs::read_to_string("/proc/self/status")
        && let Some(peak) = status.lines().find(|line| line.starts_with("VmHWM:"))
    {
        println!("{peak}");
    }
    Ok(())
}
