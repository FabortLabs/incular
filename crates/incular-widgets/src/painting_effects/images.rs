//! Image-backed painting effect descriptors.

use incular_config::Alignment;
use incular_core::Color;
use incular_image::{AnyImageProvider, ImageHandle, ImageInfo, ImageProvider};
use incular_rendering::{
    BlendMode, ColorFilter, FilterQuality, ImageFilter, Morphology, MorphologyOp,
    UnsupportedImageFilter,
};
use typed_builder::TypedBuilder;

use crate::tree::{ImageFit, ImageOptions};
use crate::{
    AlignmentGeometry, BlurController, Builder, ColorFiltered, IconTheme, ImageRepeat, ProviderImage,
    Semantics, SizedBox, Widget,
};

/// A source filter and group opacity that are ready for the retained image.
pub(crate) struct RasterPaintSources {
    pub(crate) blend: Option<BlendMode>,
    pub(crate) filter: Option<ColorFilter>,
    pub(crate) opacity: Option<f32>,
}

impl crate::tree::RasterSourceEffects {
    pub(crate) fn raster_paint_sources(self, mode: BlendMode) -> RasterPaintSources {
        let blend = (mode != BlendMode::SrcOver).then_some(mode);
        let alpha = if self.opacity.is_nan() {
            1.0
        } else {
            self.opacity
        };
        let mut filter = self.color.map(|color| {
            ColorFilter::blend(color, self.color_blend_mode.unwrap_or(BlendMode::SrcIn))
        });
        // Inversion follows tint, without building a second isolation.
        if self.invert_colors {
            filter = Some(
                filter
                    .unwrap_or_else(ColorFilter::identity)
                    .then(ColorFilter::invert(1.0)),
            );
        }
        RasterPaintSources {
            blend,
            filter,
            opacity: (alpha < 1.0).then_some(alpha),
        }
    }
}

/// Renders a raw raster image buffer directly without asset caching.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct RawImage {
    #[builder(default, setter(strip_option))]
    image: Option<ImageHandle>,
    #[builder(default, setter(strip_option, into))]
    debug_image_label: Option<std::sync::Arc<str>>,
    #[builder(
        default,
        setter(transform = |width: f32| Some(width.max(0.0)))
    )]
    pub(super) width: Option<f32>,
    #[builder(
        default,
        setter(transform = |height: f32| Some(height.max(0.0)))
    )]
    pub(super) height: Option<f32>,
    #[builder(
        default = 1.0,
        setter(transform = |scale: f32| scale.max(0.001))
    )]
    pub(super) scale: f32,
    #[builder(default, setter(strip_option))]
    color: Option<Color>,
    /// When omitted, paints with scale-down, or fill for a nine-slice.
    #[builder(default, setter(strip_option))]
    pub(super) fit: Option<ImageFit>,
    #[builder(default = ImageRepeat::NoRepeat)]
    pub(super) repeat: ImageRepeat,
    /// Flutter `alignment`: where a fitted image sits inside its box.
    #[builder(default = AlignmentGeometry::Physical(Alignment::CENTER), setter(into))]
    pub(super) alignment: AlignmentGeometry,
    /// Flutter `filterQuality`; omitted values use Medium, including mipmaps
    /// when the image is minified.
    #[builder(default, setter(strip_option))]
    pub(super) filter_quality: Option<FilterQuality>,
    #[builder(default)]
    is_anti_alias: bool,
    /// Flutter `opacity`, clamped to `0..=1`.
    #[builder(
        default = 1.0,
        setter(transform = |opacity: f32| opacity.clamp(0.0, 1.0))
    )]
    pub(super) opacity: f32,
    #[builder(default, setter(strip_option, into))]
    opacity_animation: Option<incular_animation::DoubleAnimation>,
    /// Flutter `invertColors`.
    #[builder(default = false)]
    pub(super) invert_colors: bool,
    /// Flutter `colorBlendMode`: how `color` combines with the image
    /// (`ColorFilter.mode(color, mode)`); `None` is Flutter's `srcIn`.
    #[builder(default, setter(strip_option))]
    pub(super) color_blend_mode: Option<BlendMode>,
    /// Composites the finished image against the destination (Flutter
    /// `blendMode`). Independent of the optional tint's `colorBlendMode`.
    #[builder(default = BlendMode::SrcOver)]
    blend_mode: BlendMode,
    /// Flutter `centerSlice`, in logical image pixels.
    #[builder(default, setter(strip_option))]
    pub(super) center_slice: Option<incular_core::Rect>,
    /// Flutter `matchTextDirection`.
    #[builder(default = false)]
    pub(super) match_text_direction: bool,
}

impl Default for RawImage {
    fn default() -> Self {
        Self::new()
    }
}

impl RawImage {
    #[must_use]
    pub fn new() -> Self {
        Self {
            image: None,
            debug_image_label: None,
            width: None,
            height: None,
            scale: 1.0,
            color: None,
            fit: None,
            repeat: ImageRepeat::NoRepeat,
            alignment: Alignment::CENTER.into(),
            filter_quality: None,
            is_anti_alias: false,
            opacity: 1.0,
            opacity_animation: None,
            invert_colors: false,
            color_blend_mode: None,
            blend_mode: BlendMode::SrcOver,
            center_slice: None,
            match_text_direction: false,
        }
    }

    /// Uses a decoded image and its intended logical scale. The diagnostic
    /// label does not affect layout, painting, or retained image identity.
    #[must_use]
    pub fn from_image_info(info: ImageInfo) -> Self {
        let scale = info.scale().min(f64::from(f32::MAX)) as f32;
        let label = info.shared_debug_label();
        let mut raw = Self::new().image(info.into_image()).scale(scale);
        raw.debug_image_label = label;
        raw
    }

    /// Labels this decoded image in paint diagnostics without changing its
    /// source identity or intrinsic size.
    #[must_use]
    pub fn debug_image_label(mut self, label: impl Into<std::sync::Arc<str>>) -> Self {
        self.debug_image_label = Some(label.into());
        self
    }

    #[must_use]
    pub fn image(mut self, image: ImageHandle) -> Self {
        self.image = Some(image);
        self
    }

    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width.max(0.0));
        self
    }

    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height.max(0.0));
        self
    }

    #[must_use]
    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale.max(0.001);
        self
    }

    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    #[must_use]
    pub fn fit(mut self, fit: ImageFit) -> Self {
        self.fit = Some(fit);
        self
    }

    #[must_use]
    pub fn repeat(mut self, repeat: ImageRepeat) -> Self {
        self.repeat = repeat;
        self
    }

    #[must_use]
    pub fn alignment(mut self, alignment: impl Into<AlignmentGeometry>) -> Self {
        self.alignment = alignment.into();
        self
    }

    #[must_use]
    pub fn is_anti_alias(mut self, value: bool) -> Self {
        self.is_anti_alias = value;
        self
    }

    #[must_use]
    pub fn filter_quality(mut self, quality: FilterQuality) -> Self {
        self.filter_quality = Some(quality);
        self
    }

    /// Fixed source opacity, clamped to `0..=1` and overridden by an
    /// attached opacity animation.
    #[must_use]
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0.0, 1.0);
        self
    }

    /// Drives source opacity from an animation instead of the fixed value.
    /// Samples update paint without changing the image's layout or source.
    #[must_use]
    pub fn opacity_animation(
        mut self,
        animation: impl Into<incular_animation::DoubleAnimation>,
    ) -> Self {
        self.opacity_animation = Some(animation.into());
        self
    }

    #[must_use]
    pub fn invert_colors(mut self, invert: bool) -> Self {
        self.invert_colors = invert;
        self
    }

    /// Flutter `colorBlendMode`: blends `color` with the image through
    /// [`ColorFilter::blend`] instead of the default `srcIn` tint.
    #[must_use]
    pub fn color_blend_mode(mut self, mode: BlendMode) -> Self {
        self.color_blend_mode = Some(mode);
        self
    }

    /// The configured source tint mode, before applying the default SrcIn.
    #[must_use]
    pub const fn get_color_blend_mode(&self) -> Option<BlendMode> {
        self.color_blend_mode
    }

    /// Composites the image against what's already painted. The default
    /// is source-over; this does not change how an optional tint is applied.
    #[must_use]
    pub fn blend_mode(mut self, mode: BlendMode) -> Self {
        self.blend_mode = mode;
        self
    }

    /// Flutter `centerSlice`: paints the image as a nine-slice.
    #[must_use]
    pub fn center_slice(mut self, slice: incular_core::Rect) -> Self {
        self.center_slice = Some(slice);
        self
    }

    /// Flutter `matchTextDirection`: mirrors under a right-to-left
    /// ambient direction.
    #[must_use]
    pub fn match_text_direction(mut self, matches: bool) -> Self {
        self.match_text_direction = matches;
        self
    }
}

impl From<RawImage> for Widget {
    fn from(value: RawImage) -> Self {
        Widget::image(
            value.image,
            ImageOptions {
                debug_image_label: value.debug_image_label,
                width: value.width,
                height: value.height,
                scale: if value.scale.is_finite() {
                    value.scale
                } else {
                    1.0
                },
                fit: value.fit,
                repeat: value.repeat,
                alignment: value.alignment,
                sampling: value.filter_quality.map_or(
                    FilterQuality::Medium.sampling(),
                    FilterQuality::sampling,
                ),
                center_slice: value.center_slice,
                is_anti_alias: value.is_anti_alias,
                match_text_direction: value.match_text_direction,
                destination_blend_mode: value.blend_mode,
                color: value.color,
                color_blend_mode: value.color_blend_mode,
                invert_colors: value.invert_colors,
                opacity: value.opacity,
                paint_opacity: 1.0,
                opacity_animation: value.opacity_animation,
            },
        )
    }
}

/// A decoded or provider-backed image in a square icon box.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct ImageIcon {
    #[builder(default, setter(strip_option))]
    image: Option<ImageHandle>,
    #[builder(default, setter(skip))]
    provider: Option<AnyImageProvider>,
    #[builder(default, setter(transform = |size: f32| Some(size.max(0.0))))]
    pub(super) size: Option<f32>,
    #[builder(default, setter(strip_option))]
    pub(super) color: Option<Color>,
    #[builder(default, setter(strip_option, into))]
    semantic_label: Option<String>,
    #[builder(default)]
    use_original_colors: bool,
}

impl ImageIcon {
    /// Creates a decoded image icon, or an empty square when no image is set.
    #[must_use]
    pub fn new(image: impl Into<Option<ImageHandle>>) -> Self {
        Self {
            image: image.into(),
            provider: None,
            size: None,
            color: None,
            semantic_label: None,
            use_original_colors: false,
        }
    }

    /// Resolves a cache-aware image provider through the standard Image widget.
    #[must_use]
    pub fn provider(provider: impl ImageProvider + 'static) -> Self {
        Self {
            provider: Some(AnyImageProvider::new(provider)),
            ..Self::new(None)
        }
    }

    #[must_use]
    pub fn size(mut self, size: f32) -> Self {
        self.size = Some(size.max(0.0));
        self
    }

    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self.validate_color_policy();
        self
    }

    /// Supplies the accessible label for either a loaded or an empty icon.
    #[must_use]
    pub fn semantic_label(mut self, label: impl Into<String>) -> Self {
        self.semantic_label = Some(label.into());
        self
    }

    /// Keeps source pixels' colors and alpha instead of applying a tint.
    #[must_use]
    pub fn use_original_colors(mut self, use_original_colors: bool) -> Self {
        self.use_original_colors = use_original_colors;
        self.validate_color_policy();
        self
    }

    fn validate_color_policy(&self) {
        debug_assert!(
            !self.use_original_colors || self.color.is_none(),
            "ImageIcon cannot specify a tint while use_original_colors is true"
        );
    }
}

impl From<ImageIcon> for Widget {
    fn from(value: ImageIcon) -> Self {
        value.validate_color_policy();
        Builder::new(move |context| {
            let theme = context.depend_on::<IconTheme>();
            let size = value
                .size
                .or_else(|| theme.as_ref().and_then(IconTheme::icon_size))
                .unwrap_or(24.);
            let child = if value.image.is_some() || value.provider.is_some() {
                let color = (!value.use_original_colors).then(|| {
                    let mut color = value
                        .color
                        .or_else(|| theme.as_ref().and_then(IconTheme::icon_color))
                        .unwrap_or(Color::BLACK);
                    let opacity = theme.as_ref().map_or(1., IconTheme::icon_opacity);
                    color.alpha = (f32::from(color.alpha) * opacity).round() as u8;
                    color
                });
                let options = ImageOptions {
                    width: Some(size),
                    height: Some(size),
                    fit: Some(ImageFit::ScaleDown),
                    color,
                    ..ImageOptions::default()
                };
                if let Some(provider) = &value.provider {
                    ProviderImage::from_erased(provider.clone(), options)
                        .exclude_from_semantics(true)
                        .into()
                } else {
                    Widget::image(value.image.clone(), options)
                }
            } else {
                SizedBox::square(size).into()
            };

            let mut semantics = Semantics::new(child).exclude_semantics(true);
            if let Some(label) = &value.semantic_label {
                semantics = semantics.label(label.clone());
                if let Some(direction) = context.text_direction() {
                    semantics = semantics.text_direction(direction);
                }
            }
            semantics.into()
        })
        .into()
    }
}

/// An image filter applied directly to its child subtree.
///
/// Flutter's `ImageFiltered`. [`Self::new`] accepts a general
/// [`ImageFilter`]: blur, matrix and color filters, and compositions of
/// them, each run as its own retained stage in application order. A matrix
/// filter transforms the painted child about its top-left corner without
/// moving hit testing, as Flutter's `ImageFilterLayer` does. Dilate and erode
/// have no subtree stage yet and are refused with
/// [`UnsupportedImageFilter`] instead of painting unfiltered.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct ImageFiltered {
    sigma: f32,
    #[builder(default, setter(skip))]
    pub(super) controller: Option<BlurController>,
    /// A general filter from [`Self::new`]; replaces `sigma` when set.
    #[builder(default, setter(skip))]
    filter: Option<ImageFilter>,
    /// Flutter `ImageFiltered.enabled`: a disabled filter passes its child
    /// through unchanged, keeping the configured filter.
    #[builder(default = true)]
    enabled: bool,
    #[builder(setter(into))]
    child: Widget,
}

impl ImageFiltered {
    /// Flutter `ImageFiltered(imageFilter: filter)`.
    pub fn new(
        filter: ImageFilter,
        child: impl Into<Widget>,
    ) -> Result<Self, UnsupportedImageFilter> {
        Ok(Self {
            sigma: 0.0,
            controller: None,
            filter: Some(filter),
            enabled: true,
            child: child.into(),
        })
    }

    #[must_use]
    pub fn blur(sigma: f32, child: impl Into<Widget>) -> Self {
        Self {
            sigma,
            controller: None,
            filter: None,
            enabled: true,
            child: child.into(),
        }
    }

    #[must_use]
    pub fn controlled(controller: BlurController, child: impl Into<Widget>) -> Self {
        Self {
            sigma: controller.sigma(),
            controller: Some(controller),
            filter: None,
            enabled: true,
            child: child.into(),
        }
    }

    /// Flutter `ImageFiltered.enabled`; disabling keeps the filter configured.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl From<ImageFiltered> for Widget {
    fn from(value: ImageFiltered) -> Self {
        if let Some(filter) = value.filter {
            let stages = filter.stages();
            if !value.enabled
                && stages.iter().any(|stage| matches!(stage, ImageFilter::Color(_)))
            {
                return value.child;
            }
            return stages
                .into_iter()
                .fold(value.child, |child, stage| match stage {
                    ImageFilter::Blur(blur) => Widget::blur_stage_with_profile(
                        [blur.sigma_x, blur.sigma_y],
                        None,
                        incular_rendering::BlurProfile::CoverageMask,
                        incular_rendering::TileMode::Decal,
                        None,
                        value.enabled,
                        child,
                    ),
                    ImageFilter::SampledBlur(sampled) => {
                        // An unbounded explicit decal uses the same kernel as
                        // the default subtree blur. Leave tiled/bounded paths
                        // on their existing sampling and normalization.
                        let profile = if sampled.tile_mode == incular_rendering::TileMode::Decal
                            && sampled.bounds.is_none()
                        {
                            incular_rendering::BlurProfile::CoverageMask
                        } else {
                            incular_rendering::BlurProfile::Gaussian
                        };
                        Widget::blur_stage_with_profile(
                            [sampled.blur.sigma_x, sampled.blur.sigma_y],
                            None,
                            profile,
                            sampled.tile_mode,
                            sampled.bounds,
                            value.enabled,
                            child,
                        )
                    }
                    ref stage @ (ImageFilter::Dilate { radius_x, radius_y }
                    | ImageFilter::Erode { radius_x, radius_y }) => {
                        let op = if matches!(stage, ImageFilter::Dilate { .. }) {
                            MorphologyOp::Dilate
                        } else {
                            MorphologyOp::Erode
                        };
                        Widget::from_kind(crate::tree::WidgetKind::Morphology {
                            filter: Morphology::new(op, radius_x, radius_y),
                            enabled: value.enabled,
                            child,
                        })
                    }
                    ImageFilter::Color(filter) => ColorFiltered::new(filter, child).into(),
                    matrix @ (ImageFilter::Matrix(_) | ImageFilter::SampledMatrix { .. }) => {
                        let (transform, quality) = matrix.matrix_parts().expect("matrix filter");
                        Widget::from_kind(crate::tree::WidgetKind::Transform {
                            // An identity pass-through keeps the same mounted
                            // child when the matrix effect is disabled.
                            transform: if value.enabled {
                                transform
                            } else {
                                incular_core::Transform::IDENTITY
                            },
                            source_matrix: None,
                            origin: Some(incular_core::Offset::ZERO),
                            alignment: None,
                            fraction: None,
                            transform_hit_tests: false,
                            slot: None,
                            // A matrix samples an isolated child image,
                            // not the individual transformed draws.
                            filter_quality: value.enabled.then_some(quality),
                            child: Some(child),
                        })
                    }
                    // `new` refuses these and flattens compositions.
                    ImageFilter::Compose { .. } => child,
                });
        }
        let sigma = value
            .controller
            .as_ref()
            .map_or(value.sigma, BlurController::sigma);
        Widget::blur_stage_with_profile(
            [sigma, sigma],
            value.controller,
            incular_rendering::BlurProfile::CoverageMask,
            incular_rendering::TileMode::Decal,
            None,
            value.enabled,
            value.child,
        )
    }
}
