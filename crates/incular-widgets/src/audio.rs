//! Sounds: music, speech and effects.

use std::{path::PathBuf, rc::Rc, sync::Arc, time::Duration};

use crate::{
    MediaKind, MediaOptions, MediaSource,
    media::{PlayerState, player_methods},
};

/// One sound and its playback, with the methods of a
/// [`VideoPlayerController`](crate::VideoPlayerController). Flutter has it in
/// packages such as `audioplayers`.
///
/// ```ignore
/// let music = AudioPlayer::network_url("https://example.com/song.mp3");
/// music.set_looping(true);
/// music.play();
///
/// let click = AudioPlayer::bytes(include_bytes!("click.wav").as_slice());
/// click.initialize();
/// // On every click, also while it still sounds:
/// click.restart();
/// ```
///
/// Clones share the sound. It stops when the last clone is dropped, or with
/// [`Self::dispose`]. Any number of players sound at once.
///
/// A sound goes on while the app is in the background, unlike a video: change
/// that with [`Self::options`]. The systems stop apps they do not know to play,
/// so a music player also needs what they ask for: on iOS the background mode
/// `audio`, on Android a foreground service.
#[derive(Clone)]
pub struct AudioPlayer(Rc<PlayerState>);

impl AudioPlayer {
    /// A player for `source`. Nothing is loaded before [`Self::initialize`] or
    /// [`Self::play`].
    #[must_use]
    pub fn new(source: MediaSource) -> Self {
        Self(PlayerState::new(MediaKind::Audio, source)).options(MediaOptions {
            allow_background_playback: true,
            ..MediaOptions::default()
        })
    }

    /// A sound at an `http:` or `https:` address, or a stream such as a radio
    /// station's.
    #[must_use]
    pub fn network_url(url: impl Into<String>) -> Self {
        Self::new(MediaSource::Network(url.into()))
    }

    #[must_use]
    pub fn file(path: impl Into<PathBuf>) -> Self {
        Self::new(MediaSource::File(path.into()))
    }

    /// The contents of a sound file: WAV, MP3 and AAC play everywhere.
    #[must_use]
    pub fn bytes(bytes: impl Into<Arc<[u8]>>) -> Self {
        Self::new(MediaSource::Bytes(bytes.into()))
    }

    /// Pauses and goes back to the start.
    pub fn stop(&self) {
        self.pause();
        self.seek_to(Duration::ZERO);
    }

    /// Plays from the start, wherever it is.
    pub fn restart(&self) {
        self.seek_to(Duration::ZERO);
        self.play();
    }
}

player_methods!(AudioPlayer, "sound");
