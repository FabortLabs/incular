//! The widget that shows a [`VideoTexture`].

use crate::{VideoTexture, texture::Shape};
use incular_config::Clip;
use incular_rendering::FilterQuality;
use incular_widgets::{
    BoxFit, Builder, FittedBox, RotatedBox, SizedBox, Texture, Transform, Widget,
};

/// Shows the newest frame of a [`VideoTexture`], the right way up and with its
/// aspect ratio. It takes the space it gets, and stays empty until there is a
/// frame.
#[derive(Clone, Debug)]
pub struct VideoView {
    texture: VideoTexture,
    fit: BoxFit,
    is_mirrored: bool,
    filter_quality: FilterQuality,
}

impl PartialEq for VideoView {
    fn eq(&self, other: &Self) -> bool {
        self.texture.is_same(&other.texture)
            && self.fit == other.fit
            && self.is_mirrored == other.is_mirrored
            && self.filter_quality == other.filter_quality
    }
}

impl VideoView {
    #[must_use]
    pub fn new(texture: &VideoTexture) -> Self {
        Self {
            texture: texture.clone(),
            fit: BoxFit::Contain,
            is_mirrored: false,
            filter_quality: FilterQuality::Low,
        }
    }

    /// How the picture fills the space: all of it by default. With
    /// [`BoxFit::Cover`] it leaves no gaps and what does not fit is cut off.
    #[must_use]
    pub const fn fit(mut self, fit: BoxFit) -> Self {
        self.fit = fit;
        self
    }

    /// Swaps left and right, as people expect to see themselves.
    #[must_use]
    pub const fn mirrored(mut self, mirrored: bool) -> Self {
        self.is_mirrored = mirrored;
        self
    }

    #[must_use]
    pub const fn filter_quality(mut self, quality: FilterQuality) -> Self {
        self.filter_quality = quality;
        self
    }

    fn picture(&self, shape: Shape) -> Widget {
        let size = shape.size;
        #[expect(clippy::cast_precision_loss, reason = "far below 2^24 pixels")]
        let texture = SizedBox::new()
            .width(size.width as f32)
            .height(size.height as f32)
            .child(Texture::new(0).filter_quality(self.filter_quality));
        let turns = i32::from(shape.rotation.quarter_turns());
        let mut upright: Widget = if turns == 0 {
            texture.into()
        } else {
            RotatedBox::new(turns, texture).into()
        };
        if self.is_mirrored {
            upright = Transform::flip(true, false, upright).into();
        }
        FittedBox::new(upright)
            .fit(self.fit)
            .clip_behavior(Clip::HardEdge)
            .into()
    }
}

impl From<VideoView> for Widget {
    fn from(view: VideoView) -> Self {
        // Kept by the widget, and with it the texture's place on this thread.
        let views = view.texture.views();
        let registry = views.registry.clone();
        registry.scope(Builder::new(move |_| {
            views
                .shape
                .value()
                .map_or_else(|| SizedBox::expand().into(), |shape| view.picture(shape))
        }))
    }
}
