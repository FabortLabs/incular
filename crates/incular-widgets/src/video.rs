//! Flutter's `video_player`: a controller, the widget that shows its picture,
//! and a bar to seek with.

use std::{cell::Cell, path::PathBuf, rc::Rc, time::Duration};

use incular_config::{Alignment, EdgeInsets, StackFit};
use incular_core::Color;

use crate::{
    Builder, ColoredBox, FractionallySizedBox, GestureDetector, HitTestBehavior, LayoutBuilder,
    MediaKind, MediaSource, Padding, SizedBox, Stack, Widget,
    media::{PlayerState, player_methods},
};

/// Flutter's `VideoPlayerController`: one video and its playback.
///
/// ```ignore
/// let video = VideoPlayerController::network_url("https://example.com/bee.mp4");
/// video.set_looping(true);
/// video.initialize();
/// video.play();
/// let widget = AspectRatio::new(video.value().aspect_ratio(), VideoPlayer::new(&video));
/// ```
///
/// Clones share the video. It stops when the last clone is dropped, and a
/// mounted [`VideoPlayer`] is one, or with [`Self::dispose`].
#[derive(Clone)]
pub struct VideoPlayerController(Rc<PlayerState>);

impl VideoPlayerController {
    /// A controller for `source`. Nothing is loaded before
    /// [`Self::initialize`] or [`Self::play`].
    #[must_use]
    pub fn new(source: MediaSource) -> Self {
        Self(PlayerState::new(MediaKind::Video, source))
    }

    /// Flutter's `VideoPlayerController.networkUrl`.
    #[must_use]
    pub fn network_url(url: impl Into<String>) -> Self {
        Self::new(MediaSource::Network(url.into()))
    }

    /// Flutter's `VideoPlayerController.file`.
    #[must_use]
    pub fn file(path: impl Into<PathBuf>) -> Self {
        Self::new(MediaSource::File(path.into()))
    }

    /// Flutter's `VideoPlayerController.contentUri`, for Android.
    #[must_use]
    pub fn content_uri(uri: impl Into<String>) -> Self {
        Self::new(MediaSource::ContentUri(uri.into()))
    }
}

player_methods!(VideoPlayerController, "video");

/// Flutter's `VideoPlayer`: shows a controller's picture, stretched to the
/// space it gets. Put it in an [`AspectRatio`](crate::AspectRatio) of
/// [`aspect_ratio`](crate::MediaPlayerValue::aspect_ratio). Empty until the video is ready.
#[derive(Clone, Debug)]
pub struct VideoPlayer {
    controller: VideoPlayerController,
}

impl VideoPlayer {
    #[must_use]
    pub fn new(controller: &VideoPlayerController) -> Self {
        Self {
            controller: controller.clone(),
        }
    }
}

impl From<VideoPlayer> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(video: VideoPlayer) -> Self {
        Builder::new(move |_| {
            video
                .controller
                .0
                .picture
                .value()
                .map_or_else(|| SizedBox::expand().into(), |picture| picture.widget)
        })
        .into()
    }
}

/// Flutter's `VideoProgressColors`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoProgressColors {
    pub played: Color,
    pub buffered: Color,
    pub background: Color,
}

impl Default for VideoProgressColors {
    fn default() -> Self {
        Self {
            played: Color::rgba(255, 0, 0, 178),
            buffered: Color::rgba(50, 50, 200, 51),
            background: Color::rgba(200, 200, 200, 127),
        }
    }
}

/// Flutter's `VideoProgressIndicator`: a thin bar with the played and the
/// loaded part of a video. With [`Self::allow_scrubbing`], a tap or a drag on
/// it seeks.
#[derive(Clone, Debug)]
pub struct VideoProgressIndicator {
    controller: VideoPlayerController,
    colors: VideoProgressColors,
    allow_scrubbing: bool,
    padding: EdgeInsets,
}

impl VideoProgressIndicator {
    #[must_use]
    pub fn new(controller: &VideoPlayerController) -> Self {
        Self {
            controller: controller.clone(),
            colors: VideoProgressColors::default(),
            allow_scrubbing: false,
            padding: EdgeInsets::only(0., 5., 0., 0.),
        }
    }

    #[must_use]
    pub const fn colors(mut self, colors: VideoProgressColors) -> Self {
        self.colors = colors;
        self
    }

    /// Lets the user seek; `false` by default.
    #[must_use]
    pub const fn allow_scrubbing(mut self, allow: bool) -> Self {
        self.allow_scrubbing = allow;
        self
    }

    /// The space around the bar, which takes taps too. 5 above by default.
    #[must_use]
    pub const fn padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = padding;
        self
    }
}

/// The height of Material's `LinearProgressIndicator`, which Flutter uses.
const PROGRESS_HEIGHT: f32 = 4.;

impl From<VideoProgressIndicator> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(indicator: VideoProgressIndicator) -> Self {
        let VideoProgressIndicator {
            controller,
            colors,
            allow_scrubbing,
            padding,
        } = indicator;
        let video = controller.clone();
        let bar = Builder::new(move |_| {
            let value = video.value();
            let part = |end: Duration| {
                if value.duration.is_zero() {
                    0.
                } else {
                    end.div_duration_f32(value.duration).min(1.)
                }
            };
            let loaded = value.buffered.iter().map(|range| range.end).max();
            let filled = |width: f32, color: Color| {
                FractionallySizedBox::builder()
                    .width_factor(width)
                    .alignment(Alignment::CENTER_LEFT)
                    .child(ColoredBox::new(color, SizedBox::expand()))
                    .build()
            };
            SizedBox::new()
                .height(PROGRESS_HEIGHT)
                .child(
                    Stack::new([
                        Widget::from(ColoredBox::new(colors.background, SizedBox::expand())),
                        filled(part(loaded.unwrap_or_default()), colors.buffered).into(),
                        filled(part(value.position), colors.played).into(),
                    ])
                    .fit(StackFit::Expand),
                )
                .into()
        });
        let bar = Padding::new(padding, bar);
        if allow_scrubbing {
            scrubber(controller, bar.into())
        } else {
            bar.into()
        }
    }
}

/// Flutter's `VideoScrubber`: taps and drags across `child` seek.
fn scrubber(controller: VideoPlayerController, child: Widget) -> Widget {
    let resume = Rc::new(Cell::new(false));
    LayoutBuilder::new(move |_, constraints| {
        let width = constraints.max_width();
        let seek = {
            let controller = controller.clone();
            Rc::new(move |x: f32| {
                let value = controller.0.value.value_untracked();
                if value.is_initialized && width > 0. {
                    let part = f64::from((x / width).clamp(0., 1.));
                    controller.seek_to(value.duration.mul_f64(part));
                }
            })
        };
        let started = (controller.clone(), resume.clone());
        let ended = (controller.clone(), resume.clone());
        let tapped = seek.clone();
        GestureDetector::new(child.clone())
            .behavior(HitTestBehavior::Opaque)
            .on_tap_down(move |details| tapped(details.local_position.x))
            .on_horizontal_drag_start(move |_| {
                let (controller, resume) = &started;
                let value = controller.0.value.value_untracked();
                resume.set(value.is_initialized && value.is_playing);
                if resume.get() {
                    controller.pause();
                }
            })
            .on_horizontal_drag_update(move |details| seek(details.local_position.x))
            .on_horizontal_drag_end(move |_| {
                let (controller, resume) = &ended;
                let value = controller.0.value.value_untracked();
                if resume.take() && value.position != value.duration {
                    controller.play();
                }
            })
            .into()
    })
    .into()
}
