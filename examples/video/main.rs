//! A video from the network in the system's player: Media3, AVPlayer, Windows'
//! MediaPlayer, GStreamer or the browser, all behind one controller.
//!
//! Full screen is a flag here, not a route. A [`PopScope`] makes Android's Back
//! leave it before it leaves the app.
use std::time::Duration;

use incular::{
    material::{FilledButton, OutlinedButton},
    prelude::*,
};
use ui::Ui;

/// Set `INCULAR_VIDEO_URL` while building to play something else.
const URL: &str = match option_env!("INCULAR_VIDEO_URL") {
    Some(url) => url,
    None => "https://flutter.github.io/assets-for-api-docs/assets/videos/bee.mp4",
};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

fn main() {
    let video = VideoPlayerController::network_url(URL);
    video.set_looping(true);
    // The widgets watch the controller, so nothing waits for the result.
    video.initialize();
    let full_screen = Signal::new(false);

    let mut options = WindowOptions::new("Video");
    options.initial_logical_size = Size::new(800.0, 740.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let is_full = full_screen.get();
        let leave = full_screen.clone();
        let content = if is_full {
            ColoredBox::new(Color::BLACK, Center::new(picture(&video))).into()
        } else {
            page(&ui, &video, &full_screen)
        };
        PopScope::new(content)
            .can_pop(!is_full)
            .on_pop_invoked(move |did_pop| {
                if !did_pop {
                    leave.set(false);
                }
            })
            .into()
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native video application");
}

/// The picture in its own shape, over the seek bar.
fn picture(video: &VideoPlayerController) -> Widget {
    let video = video.clone();
    Builder::new(move |_| {
        AspectRatio::new(video.value().aspect_ratio(), VideoPlayer::new(&video)).into()
    })
    .into()
}

fn page(ui: &Ui, video: &VideoPlayerController, full_screen: &Signal<bool>) -> Widget {
    let full_screen = full_screen.clone();
    let controls = {
        let (ui, video) = (ui.clone(), video.clone());
        Builder::new(move |_| {
            let value = video.value();
            let state = match &value.error {
                Some(error) => ui.tag(error.to_string(), ui::ROSE),
                None if !value.is_initialized => ui.tag("Loading", ui::AMBER),
                None => ui
                    .muted(format!(
                        "{} / {}",
                        clock(value.position),
                        clock(value.duration)
                    ))
                    .into(),
            };
            let toggle = video.clone();
            let playing = value.is_playing;
            let enter = full_screen.clone();
            ui.flow([
                FilledButton::new(if playing { "Pause" } else { "Play" })
                    .on_click(move || {
                        if playing {
                            toggle.pause()
                        } else {
                            toggle.play()
                        }
                    })
                    .into(),
                OutlinedButton::new("Full screen")
                    .on_click(move || _ = enter.set(true))
                    .into(),
                state,
            ])
        })
    };
    ui.page(
        "Video",
        "The system's own player inside the widget tree.",
        [ui.section(
            "Bees",
            "Frames stay on the GPU and repaint without rebuilding a widget. Drag the bar to \
             seek. In full screen, Android's Back returns to this page first.",
            ui.stack([
                ClipRRect::new(8.0, picture(video)).into(),
                VideoProgressIndicator::new(video)
                    .allow_scrubbing(true)
                    .into(),
                controls.into(),
            ]),
        )],
    )
}

fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
