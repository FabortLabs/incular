//! Real-GPU evidence that a scrolled list drawn from the slot table shows
//! every row it should while the renderer skips the rows the table keeps
//! outside the viewport.
//!
//! A slot's content is recorded past its clip so it can scroll without a
//! new recording, and the renderer leaves the instances at either end of a
//! batch undrawn while they lie outside the batch's clip. The window
//! scrolls a list of coloured, labelled rows in steps, some within the
//! recorded margin (slot-table frames) and some past it (new recordings):
//! every row in view must show its colour, and every fully visible row its
//! label, or a row the table moved into view was skipped.
//!
//! Actual GPU presentation stays native-only: this target runs solely when
//! `INCULAR_DESKTOP_LIVE_TESTS` is exactly `1` and fails on any
//! initialization error instead of passing silently.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use incular_animation::schedule_frame_callback;
use incular_core::{Color, Size};
use incular_desktop::run_application;
use incular_platform::WindowOptions;
use incular_runtime::{Application, GpuResourceSummary, Simulation, SimulationError};
use incular_widgets::internal::ScrollView;
use incular_widgets::{
    Column, Container, DefaultTextStyle, Directionality, ScrollController, SizedBox, Text,
    TextDirection, TextStyle, Widget,
};

const WIN_W: f32 = 160.;
const WIN_H: f32 = 120.;
const ROW: f32 = 20.;
const ROWS: usize = 40;
/// Scroll offsets, in order: the first ones stay within the half viewport
/// a slot records past its clip, the later ones go past it.
const OFFSETS: [f32; 13] = [
    0., 4., 9., 15., 26., 38., 51., 59., 75., 110., 140., 170., 200.,
];

fn row_color(index: usize) -> [u8; 4] {
    let step = index as u32;
    [
        (20 + step * 37 % 120) as u8,
        (30 + step * 53 % 100) as u8,
        (60 + step * 29 % 120) as u8,
        255,
    ]
}

fn color(rgba: [u8; 4]) -> Color {
    Color::rgba(rgba[0], rgba[1], rgba[2], rgba[3])
}

fn list(scroll: &ScrollController) -> Widget {
    let rows: Vec<Widget> = (0..ROWS)
        .map(|index| {
            SizedBox::from_dimensions(
                Some(WIN_W),
                Some(ROW),
                Some(
                    Container::new()
                        .background(color(row_color(index)))
                        .child(Text::new(format!("Row {index} label"))),
                ),
            )
            .into()
        })
        .collect();
    let content = ScrollView::vertical(scroll.clone(), Widget::from(Column::new(rows)));
    Directionality::new(
        TextDirection::Ltr,
        DefaultTextStyle::new(TextStyle::new().color(Color::WHITE), content),
    )
    .into()
}

/// Jumps `scroll` to the offset in `target` (an `f32`'s bits) every frame.
fn follow(scroll: ScrollController, target: Arc<AtomicU32>) {
    schedule_frame_callback(move |_| {
        let offset = f32::from_bits(target.load(Ordering::SeqCst));
        if scroll.offset() != offset {
            scroll.jump_to(offset);
        }
        follow(scroll, target);
    });
}

/// One captured scroll position.
struct Shot {
    offset: f32,
    width: usize,
    scale: f32,
    pixels: Vec<u8>,
}

impl Shot {
    fn pixel(&self, x: f32, y: f32) -> [u8; 4] {
        let start = ((y * self.scale) as usize * self.width + (x * self.scale) as usize) * 4;
        self.pixels[start..start + 4]
            .try_into()
            .expect("four channels")
    }
}

fn capture(simulation: &Simulation, offset: f32) -> Result<Shot, SimulationError> {
    let shot = simulation.capture()?;
    Ok(Shot {
        offset,
        width: shot.width() as usize,
        scale: shot.width() as f32 / WIN_W,
        pixels: shot.pixels().to_vec(),
    })
}

fn scroll_through(
    simulation: &Simulation,
    target: &AtomicU32,
) -> Result<(Vec<Shot>, GpuResourceSummary), SimulationError> {
    let mut shots = Vec::new();
    for offset in OFFSETS {
        target.store(offset.to_bits(), Ordering::SeqCst);
        for _ in 0..4 {
            simulation.wait_for_frame()?;
        }
        shots.push(capture(simulation, offset)?);
    }
    Ok((shots, simulation.query_gpu_resources()?))
}

/// Every row in view shows its colour right of its label (clear of the
/// scrollbar), and every row fully in view shows its label: pixels well
/// away from the row colour.
fn assert_rows(shot: &Shot) {
    for index in 0..ROWS {
        let top = index as f32 * ROW - shot.offset;
        let center = top + ROW / 2.;
        if !(1. ..WIN_H - 1.).contains(&center) {
            continue;
        }
        let expected = row_color(index);
        let pixel = shot.pixel(WIN_W - 30., center);
        assert!(
            pixel
                .iter()
                .zip(expected)
                .all(|(got, want)| got.abs_diff(want) <= 2),
            "offset {}: row {index} shows {pixel:?}, want {expected:?}",
            shot.offset
        );
        if top < 0. || top + ROW > WIN_H {
            continue;
        }
        let mut label = 0;
        let mut y = top + 2.;
        while y < top + ROW - 2. {
            let mut x = 2.;
            while x < WIN_W / 2. {
                let pixel = shot.pixel(x, y);
                if pixel
                    .iter()
                    .zip(expected)
                    .take(3)
                    .any(|(got, want)| got.abs_diff(want) > 60)
                {
                    label += 1;
                }
                x += 1. / shot.scale;
            }
            y += 1. / shot.scale;
        }
        assert!(
            label >= 8,
            "offset {}: row {index} shows no label ({label} label pixels)",
            shot.offset
        );
    }
}

fn slot_trimming() {
    let scroll = ScrollController::new();
    let target = Arc::new(AtomicU32::new(0f32.to_bits()));
    let mut application = Application::new(|_| Widget::box_(Size::new(WIN_W, WIN_H), Color::BLACK))
        .expect("bootstrap application");
    let bootstrap = application.primary_window();
    let (window_scroll, window_target) = (scroll.clone(), target.clone());
    let mut started = false;
    let window = application
        .open_window_with(
            WindowOptions {
                initial_logical_size: Size::new(WIN_W, WIN_H),
                decorations: false,
                ..WindowOptions::new("Incular slot trimming")
            },
            move |_| {
                if !std::mem::replace(&mut started, true) {
                    follow(window_scroll.clone(), window_target.clone());
                }
                list(&window_scroll)
            },
        )
        .expect("open slot trimming window");
    assert!(application.close_window(bootstrap));

    let simulation = application.simulation().window(&window);
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for _ in 0..4 {
                simulation.wait_for_frame()?;
            }
            let report = scroll_through(&simulation, &target);
            window.close().expect("close bridge remains active");
            report
        }));
        sender.send(result).expect("send slot trimming report");
    });

    let settled = Arc::new(AtomicBool::new(false));
    let watchdog_settled = settled.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(180));
        if !watchdog_settled.load(Ordering::SeqCst) {
            eprintln!("slot_trimming: watchdog expired before completion");
            std::process::exit(2);
        }
    });

    let run_result = run_application(application);
    let report = receiver
        .recv_timeout(Duration::from_secs(120))
        .expect("slot trimming regression did not complete");
    run_result.expect("desktop event loop failed");
    let (shots, gpu) = report
        .expect("slot trimming worker panicked")
        .map_err(|error| format!("slot trimming simulation failed: {error:?}"))
        .expect("slot trimming simulation failed");
    eprintln!(
        "slot trimming: {} slot-table frames, {} instances skipped",
        gpu.slot_table_frames, gpu.slot_instances_skipped
    );
    for shot in &shots {
        assert_rows(shot);
    }
    assert!(
        gpu.slot_table_frames > 0,
        "some scroll steps redrew the kept batches"
    );
    assert!(
        gpu.slot_instances_skipped > 0,
        "rows recorded past the viewport were left undrawn"
    );
    settled.store(true, Ordering::SeqCst);
}

#[test]
fn live() {
    if std::env::var("INCULAR_DESKTOP_LIVE_TESTS").as_deref() != Ok("1") {
        eprintln!(
            "slot_trimming: skipped live native regression; \
             set INCULAR_DESKTOP_LIVE_TESTS=1 to run"
        );
        return;
    }
    slot_trimming();
}
