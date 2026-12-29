use incular_config::{Axis, Clip};
use incular_core::{Color, Offset, Rect, Size, Transform as CoreTransform};
use incular_rendering::{
    Brush, CornerRadii, DisplayList, DropShadowEffect, FillRule, FollowerLayer, GaussianBlur,
    LayerClipGeometry, LayerId, LayerTree, Path, RRect, RSuperellipse,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use crate::layout::ClipDelegate;

use crate::layout::ClipShape;
use crate::painting_effects::RasterPaintSources;
use crate::tree::{RenderKind, WidgetKind};

mod grid_stretch;
mod image_chain;
pub(crate) use grid_stretch::GridStretchPaint;
use grid_stretch::{ScrollStretchLayers, attach_without_displacing};
use image_chain::ImageFilterLayers;

/// Child layers gathered for one call.
type LayerList = smallvec::SmallVec<[LayerId; 4]>;

enum BoxPaintClip<'a> {
    LayoutBounds,
    Custom(&'a ClipDelegate),
}

/// Whether a widget clips raster output through a compositor clip layer.
/// `Clip::None` disables clipping; every other behavior clips.
fn widget_clips(widget: &WidgetKind) -> bool {
    match widget {
        WidgetKind::ClipOval { clip_behavior, .. } => *clip_behavior != Clip::None,
        WidgetKind::ClipRect {
            clip_behavior,
            child,
            ..
        }
        | WidgetKind::ClipRRect {
            clip_behavior,
            child,
            ..
        }
        | WidgetKind::ClipPath {
            clip_behavior,
            child,
            ..
        }
        | WidgetKind::FittedBox {
            clip_behavior,
            child,
            ..
        }
        | WidgetKind::Unconstrained {
            clip_behavior,
            child,
            ..
        } => child.is_some() && *clip_behavior != Clip::None,
        WidgetKind::Flex { clip_behavior, .. }
        | WidgetKind::Wrap { clip_behavior, .. }
        | WidgetKind::Stack { clip_behavior, .. }
        | WidgetKind::IndexedStack { clip_behavior, .. }
        | WidgetKind::Scroll { clip_behavior, .. } => *clip_behavior != Clip::None,
        WidgetKind::SliverViewport { config } => config.clip_behavior != Clip::None,
        WidgetKind::TwoDimensionalScrollView { config }
        | WidgetKind::TwoDimensionalViewport { config } => config.clip_behavior() != Clip::None,
        WidgetKind::ListWheelScrollView { config } | WidgetKind::ListWheelViewport { config } => {
            config.clip_behavior() != Clip::None
        }
        WidgetKind::CustomLayout { delegate, .. } => delegate
            .overflow_clip()
            .is_some_and(|clip| clip != Clip::None),
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AttachmentSpec {
    Direct,
    Transform,
    Projection,
    Clip,
    OverflowClip,
    Opacity,
    Blur,
    ViewportStretch,
    DropShadow,
    BannerShadow {
        style: crate::BlurStyle,
        blurred: bool,
    },
    Paragraph {
        shadow: bool,
    },
    Editable,
    ColorFilter,
    ImageFilterChain,
    Blend,
    RasterEffects(u8),
    ShaderMask,
    BackdropFilter,
    Annotation,
    Leader,
    Follower,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LayerSpec {
    picture: bool,
    foreground_picture: bool,
    attachment: AttachmentSpec,
}

impl LayerSpec {
    fn for_widget(widget: &WidgetKind) -> Self {
        let foreground_picture = matches!(widget, WidgetKind::Table { border: Some(border), .. } if border.has_paint())
            || matches!(
                widget,
                WidgetKind::RawScrollbar { .. }
                    | WidgetKind::CustomPaint {
                        foreground_painter: Some(_),
                        ..
                    }
            );
        let attachment = match widget {
            WidgetKind::Scroll { .. } | WidgetKind::SliverViewport { .. } => {
                if widget_clips(widget) {
                    AttachmentSpec::Clip
                } else {
                    AttachmentSpec::Transform
                }
            }
            WidgetKind::ListWheelScrollView { .. }
            | WidgetKind::ListWheelViewport { .. }
            | WidgetKind::TwoDimensionalScrollView { .. }
            | WidgetKind::TwoDimensionalViewport { .. }
                if widget_clips(widget) =>
            {
                AttachmentSpec::Clip
            }
            WidgetKind::ClipRect { .. }
            | WidgetKind::ClipRRect { .. }
            | WidgetKind::ClipOval { .. }
            | WidgetKind::ClipPath { .. }
            | WidgetKind::FittedBox { .. }
                if widget_clips(widget) =>
            {
                AttachmentSpec::Clip
            }
            WidgetKind::Unconstrained { .. }
            | WidgetKind::Flex { .. }
            | WidgetKind::Wrap { .. }
            | WidgetKind::Stack { .. }
            | WidgetKind::IndexedStack { .. }
            | WidgetKind::CustomLayout { .. }
                if widget_clips(widget) =>
            {
                AttachmentSpec::OverflowClip
            }
            WidgetKind::Transform {
                source_matrix: Some(matrix),
                ..
            } if crate::tree::has_planar_perspective(matrix) => AttachmentSpec::Projection,
            WidgetKind::PersistentHeader { .. }
            | WidgetKind::Translate { .. }
            | WidgetKind::Transform { .. }
            | WidgetKind::InlineScale { .. }
            | WidgetKind::Scale { .. }
            | WidgetKind::Affine { .. }
            | WidgetKind::Rotation { .. }
            | WidgetKind::FittedBox { .. }
            | WidgetKind::RepaintBoundary {
                enabled: Some(true),
                ..
            } => AttachmentSpec::Transform,
            WidgetKind::Opacity { .. } => AttachmentSpec::Opacity,
            WidgetKind::Blur { enabled: true, .. } => AttachmentSpec::Blur,
            WidgetKind::ViewportStretch { .. } => AttachmentSpec::ViewportStretch,
            WidgetKind::DropShadow { .. } => AttachmentSpec::DropShadow,
            WidgetKind::Banner { shadow, .. } if shadow.color.alpha != 0 => {
                let blurred = shadow.blur_radius.is_finite() && shadow.blur_radius > 0.;
                AttachmentSpec::BannerShadow {
                    style: if blurred {
                        shadow.blur_style
                    } else {
                        crate::BlurStyle::Normal
                    },
                    blurred,
                }
            }
            WidgetKind::Text { style, .. } => AttachmentSpec::Paragraph {
                shadow: crate::utilities::layered_text_shadow(&style.shadows).is_some(),
            },
            WidgetKind::TextField(_) => AttachmentSpec::Editable,
            WidgetKind::ColorFiltered { .. } => AttachmentSpec::ColorFilter,
            WidgetKind::ImageFilterChain { .. } => AttachmentSpec::ImageFilterChain,
            WidgetKind::Blend { .. } => AttachmentSpec::Blend,
            WidgetKind::Image {
                image: Some(_),
                blend_mode,
                source_effects,
                opacity_animation,
                ..
            } => raster_attachment_spec(image_raster_sources(
                *source_effects,
                *blend_mode,
                opacity_animation.as_ref().map(|_| 1.0),
            )),
            WidgetKind::ShaderMask { child: Some(_), .. } => AttachmentSpec::ShaderMask,
            WidgetKind::BackdropFilter { child: Some(_), .. } => AttachmentSpec::BackdropFilter,
            WidgetKind::AnnotatedRegion { .. } => AttachmentSpec::Annotation,
            WidgetKind::CompositedTransformTarget { .. } => AttachmentSpec::Leader,
            WidgetKind::CompositedTransformFollower { .. } => AttachmentSpec::Follower,
            _ => AttachmentSpec::Direct,
        };
        Self {
            picture: needs_picture(widget),
            foreground_picture,
            attachment,
        }
    }
}

fn untracked_image_opacity(animation: &incular_animation::DoubleAnimation) -> f32 {
    // The render dependency belongs to the image, not its parent builder.
    let _untracked = incular_core::reactivity::TrackingGuard::untracked();
    animation.value()
}

fn image_raster_sources(
    effects: crate::tree::RasterSourceEffects,
    blend: incular_rendering::BlendMode,
    animated_opacity: Option<f32>,
) -> RasterPaintSources {
    let mut source = effects.raster_paint_sources(blend);
    // Reserve the stage even at alpha 1, so a later animation sample
    // only updates the compositor and never replaces the picture.
    if let Some(alpha) = animated_opacity {
        source.opacity = Some(incular_rendering::normalize_opacity(alpha));
    }
    source
}

fn raster_attachment_spec(source: RasterPaintSources) -> AttachmentSpec {
    let stages = raster_stage_bits(
        source.filter.is_some(),
        source.opacity.is_some(),
        source.blend.is_some(),
    );
    if stages == 0 {
        AttachmentSpec::Direct
    } else {
        AttachmentSpec::RasterEffects(stages)
    }
}

fn raster_stage_bits(filter: bool, opacity: bool, blend: bool) -> u8 {
    u8::from(filter) | (u8::from(opacity) << 1) | (u8::from(blend) << 2)
}

#[derive(Clone, Debug, Default)]
pub(crate) struct RasterEffectLayers {
    filter: Option<LayerId>,
    opacity: Option<LayerId>,
    blend: Option<LayerId>,
}

impl RasterEffectLayers {
    fn ids(&self) -> [Option<LayerId>; 3] {
        [self.filter, self.opacity, self.blend]
    }

    fn flags(&self) -> u8 {
        raster_stage_bits(
            self.filter.is_some(),
            self.opacity.is_some(),
            self.blend.is_some(),
        )
    }

    fn attach(&self, compositor: &mut LayerTree, root: LayerId, picture: Option<LayerId>) {
        let mut child = picture;
        for stage in self.ids().into_iter().flatten() {
            compositor.set_children(stage, child.as_slice());
            child = Some(stage);
        }
        compositor.set_children(root, child.as_slice());
    }

    fn reconcile(&mut self, compositor: &mut LayerTree, source: RasterPaintSources) {
        fn stage<T>(
            id: &mut Option<LayerId>,
            desired: Option<T>,
            compositor: &mut LayerTree,
            create: impl FnOnce(&mut LayerTree, T) -> LayerId,
        ) {
            match (*id, desired) {
                (None, Some(value)) => *id = Some(create(compositor, value)),
                (Some(old), None) => {
                    compositor.remove(old);
                    *id = None;
                }
                _ => {}
            }
        }
        stage(
            &mut self.filter,
            source.filter,
            compositor,
            |tree, filter| tree.create_color_filter_with_bounds(filter, true),
        );
        stage(
            &mut self.opacity,
            source.opacity,
            compositor,
            LayerTree::create_image_opacity,
        );
        stage(
            &mut self.blend,
            source.blend,
            compositor,
            LayerTree::create_blend,
        );
    }

    fn update(&self, compositor: &mut LayerTree, source: RasterPaintSources) {
        if let (Some(layer), Some(filter)) = (self.filter, source.filter) {
            compositor.update_color_filter(layer, filter);
        }
        if let Some(layer) = self.opacity {
            compositor.update_opacity(layer, source.opacity.unwrap_or(1.0));
        }
        if let (Some(layer), Some(blend)) = (self.blend, source.blend) {
            compositor.update_blend(layer, blend);
        }
    }
}

/// Extra layers are owned only while a paragraph has visual overflow.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ParagraphFadeLayers {
    mask: LayerId,
    clip: LayerId,
    selection: LayerId,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct EditableInlineLayers {
    transform: LayerId,
    clip: Option<LayerId>,
}

#[derive(Clone, Debug)]
pub(crate) struct BannerShadowLayers {
    transform: LayerId,
    blur: Option<LayerId>,
    mask: LayerId,
    // Complex blur styles combine the blurred mask and its hard source.
    composition: Option<BannerShadowComposition>,
    style: crate::BlurStyle,
}

#[derive(Clone, Debug)]
struct BannerShadowComposition {
    hard: LayerId,
    operation: LayerId,
    group: LayerId,
    opacity: LayerId,
}

impl BannerShadowLayers {
    fn new(compositor: &mut LayerTree, style: crate::BlurStyle, blurred: bool) -> Self {
        use incular_rendering::{BlendMode, BlurProfile};
        let transform = compositor.create_transform(CoreTransform::IDENTITY);
        let profile = match style {
            crate::BlurStyle::Outer | crate::BlurStyle::Inner => BlurProfile::RectangleCoverageMask,
            _ => BlurProfile::RectangleMask,
        };
        let mask = compositor.create_picture(
            DisplayList::default(),
            Rect::from_origin_size(Offset::ZERO, Size::ZERO),
        );
        let blur = blurred.then(|| {
            let layer = compositor.create_blur_with_profile(GaussianBlur::new(0., 0.), profile);
            compositor.set_children(layer, [mask]);
            layer
        });
        let painted_mask = blur.unwrap_or(mask);
        let composition = match style {
            crate::BlurStyle::Normal => {
                compositor.set_children(transform, [painted_mask]);
                None
            }
            _ => {
                let hard = compositor.create_picture(
                    DisplayList::default(),
                    Rect::from_origin_size(Offset::ZERO, Size::ZERO),
                );
                let group = compositor.create_blend(BlendMode::SrcOver);
                let opacity = compositor.create_opacity(1.);
                let operation = compositor.create_blend(match style {
                    crate::BlurStyle::Outer => BlendMode::DstOut,
                    crate::BlurStyle::Inner => BlendMode::SrcIn,
                    _ => BlendMode::SrcOver,
                });
                let (base, top) = if style == crate::BlurStyle::Inner {
                    (hard, painted_mask)
                } else {
                    (painted_mask, hard)
                };
                compositor.set_children(operation, [top]);
                compositor.set_children(group, [base, operation]);
                compositor.set_children(opacity, [group]);
                compositor.set_children(transform, [opacity]);
                Some(BannerShadowComposition {
                    hard,
                    operation,
                    group,
                    opacity,
                })
            }
        };
        Self {
            transform,
            blur,
            mask,
            composition,
            style,
        }
    }

    fn update(
        &self,
        compositor: &mut LayerTree,
        geometry: crate::utilities::BannerGeometry,
        shadow: crate::BoxShadow,
    ) {
        compositor.update_transform(
            self.transform,
            CoreTransform::translation(geometry.translation)
                .then(CoreTransform::rotation(geometry.rotation)),
        );
        let sigma = crate::utilities::banner_shadow_sigma(shadow.blur_radius);
        if let Some(blur) = self.blur {
            compositor.update_blur(blur, GaussianBlur::new(sigma, sigma));
        }
        let color = if self.composition.is_some() {
            Color {
                alpha: 255,
                ..shadow.color
            }
        } else {
            shadow.color
        };
        let mut display = DisplayList::default();
        if shadow.color.alpha != 0 {
            display.push(incular_rendering::PaintCommand::Rect {
                rect: geometry.rect,
                color,
            });
        }
        if let Some(composition) = &self.composition {
            compositor.update_opacity(composition.opacity, f32::from(shadow.color.alpha) / 255.);
            compositor.update_picture_if_changed(composition.hard, &display, geometry.rect);
        }
        compositor.update_picture_if_changed(self.mask, &display, geometry.rect);
    }

    fn remove(&self, compositor: &mut LayerTree) {
        if let Some(c) = &self.composition {
            for layer in [c.opacity, c.group, c.operation, c.hard] {
                compositor.remove(layer);
            }
        }
        compositor.remove(self.transform);
        if let Some(blur) = self.blur {
            compositor.remove(blur);
        }
        compositor.remove(self.mask);
    }
}

/// The layers around a text's glyph picture.
#[derive(Clone, Debug, Default)]
pub(crate) struct ParagraphLayers {
    shadow: Option<LayerId>,
    fade: Option<Rc<ParagraphFadeLayers>>,
    clip: Option<LayerId>,
    handle_leaders: Option<Rc<Vec<(incular_rendering::LayerLink, LayerId)>>>,
}

/// The layers an editor adds to its pictures.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct EditableLayers {
    handles: [Option<LayerId>; 2],
    inline: Option<EditableInlineLayers>,
}

#[derive(Clone, Debug)]
pub(crate) enum LayerAttachment {
    Direct,
    Transform {
        layer: LayerId,
    },
    Projection {
        layer: LayerId,
    },
    Clip {
        clip: LayerId,
        content: LayerId,
        overflow_active: Cell<Option<bool>>,
    },
    /// The clip of a layout that rarely needs one: a stack or a flex clips
    /// only what overflows it. Its children hang directly below the root
    /// until they do, and below the clip while they do.
    OverflowClip(OverflowClip),
    Opacity {
        layer: Option<LayerId>,
    },
    Blur {
        layer: LayerId,
    },
    ViewportStretch {
        layer: LayerId,
    },
    DropShadow {
        layer: LayerId,
    },
    BannerShadow(Rc<BannerShadowLayers>),
    /// Boxed, like `Editable`: every render object holds an attachment, and
    /// most text needs none of these layers.
    Paragraph(Option<Box<ParagraphLayers>>),
    Editable(Box<EditableLayers>),
    ColorFilter {
        layer: LayerId,
    },
    Blend {
        layer: LayerId,
    },
    RasterEffects(Rc<RasterEffectLayers>),
    ImageFilterChain(Rc<RefCell<ImageFilterLayers>>),
    ShaderMask {
        layer: LayerId,
    },
    BackdropFilter {
        layer: LayerId,
    },
    Annotation {
        layer: LayerId,
    },
    Leader {
        layer: LayerId,
    },
    Follower {
        layer: LayerId,
    },
}

/// See [`LayerAttachment::OverflowClip`].
#[derive(Clone, Debug, Default)]
pub(crate) struct OverflowClip {
    /// Made for the first overflow, then kept.
    layer: Cell<Option<LayerId>>,
    active: Cell<bool>,
}

impl OverflowClip {
    /// The clip, while the children hang below it.
    fn active(&self) -> Option<LayerId> {
        self.layer.get().filter(|_| self.active.get())
    }
}

impl LayerAttachment {
    pub(crate) fn primary_layer(&self) -> Option<LayerId> {
        match self {
            Self::Direct | Self::Paragraph(_) | Self::Editable(_) => None,
            Self::BannerShadow(layers) => Some(layers.transform),
            Self::RasterEffects(layers) => layers.blend.or(layers.opacity).or(layers.filter),
            Self::ImageFilterChain(layers) => layers.borrow().outer(),
            Self::Opacity { layer } => *layer,
            Self::Transform { layer }
            | Self::Projection { layer }
            | Self::Blur { layer }
            | Self::ViewportStretch { layer }
            | Self::DropShadow { layer }
            | Self::ColorFilter { layer }
            | Self::Blend { layer }
            | Self::ShaderMask { layer }
            | Self::BackdropFilter { layer }
            | Self::Annotation { layer }
            | Self::Leader { layer }
            | Self::Follower { layer } => Some(*layer),
            Self::Clip { clip, .. } => Some(*clip),
            Self::OverflowClip(clip) => clip.active(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ScrollbarThumbLayers {
    transform: LayerId,
    picture: LayerId,
    /// The size and color the picture holds, if it holds a thumb.
    drawn: Option<(Size, Color)>,
}

/// What a scroll view's scrollbar thumb paints, in the view's coordinates.
/// The neutral scrollbar has no radius or shape: rounded thumbs belong
/// to explicitly styled controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScrollbarThumbPaint {
    pub(crate) rect: Rect,
    pub(crate) color: Color,
}

#[derive(Clone, Debug)]
pub(crate) struct RenderLayers {
    pub(crate) root: LayerId,
    pub(crate) picture: Option<LayerId>,
    pub(crate) foreground_picture: Option<LayerId>,
    /// The entry of this node's debug overlay, under which its picture and
    /// the blurred sliver guides live.
    #[cfg(debug_assertions)]
    debug_foreground: Option<Box<DebugForeground>>,
    #[cfg(debug_assertions)]
    debug_image_filter: Option<LayerId>,
    pub(crate) attachment: LayerAttachment,
    scroll_stretch: Option<Rc<ScrollStretchLayers>>,
    /// A scroll view's scrollbar thumb: a translation over a picture of the
    /// thumb at the origin, above the view's own picture. Scrolling then
    /// moves a layer instead of repainting the view, so the scene can keep
    /// its recording and move both through slots.
    /// Boxed: only scroll views have one.
    scrollbar_thumb: Option<Box<ScrollbarThumbLayers>>,
    /// Retained even through Clip::None so clipping-only updates do not
    /// need to remeasure the positioned children.
    layout_overflow: Cell<bool>,
    /// Shared by painted clipping and hit testing even if the paint stage
    /// is disabled. Only clip objects with resolved geometry allocate it.
    clip_geometry: Option<Rc<RefCell<Option<CachedClip>>>>,
}

impl RenderLayers {
    pub(crate) fn create(compositor: &mut LayerTree, widget: &WidgetKind) -> Self {
        let spec = LayerSpec::for_widget(widget);
        let caches_clip_geometry = matches!(
            widget,
            WidgetKind::ClipRect { .. }
                | WidgetKind::ClipRRect { .. }
                | WidgetKind::ClipOval { .. }
                | WidgetKind::ClipPath { .. }
                | WidgetKind::SliverViewport { .. }
        );
        let root = compositor.create_transform(CoreTransform::translation(Offset::ZERO));
        let picture = spec.picture.then(|| {
            compositor.create_picture(
                DisplayList::new(),
                Rect::from_origin_size(Offset::ZERO, Size::ZERO),
            )
        });
        let foreground_picture = spec.foreground_picture.then(|| {
            compositor.create_picture(
                DisplayList::new(),
                Rect::from_origin_size(Offset::ZERO, Size::ZERO),
            )
        });

        let attachment = match widget {
            WidgetKind::Scroll { .. } | WidgetKind::SliverViewport { .. }
                if widget_clips(widget) =>
            {
                let clip =
                    compositor.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::ZERO));
                let content = compositor.create_transform(CoreTransform::translation(Offset::ZERO));
                compositor.set_children(
                    root,
                    std::iter::once(clip).chain(picture).collect::<LayerList>(),
                );
                compositor.set_children(clip, [content]);
                LayerAttachment::Clip {
                    clip,
                    content,
                    overflow_active: Cell::new(None),
                }
            }
            // `Clip.none`: the scrolled content keeps its offset transform
            // but paints past the viewport bounds.
            WidgetKind::Scroll { .. } | WidgetKind::SliverViewport { .. } => {
                let layer = compositor.create_transform(CoreTransform::translation(Offset::ZERO));
                compositor.set_children(
                    root,
                    std::iter::once(layer).chain(picture).collect::<LayerList>(),
                );
                LayerAttachment::Transform { layer }
            }
            WidgetKind::ListWheelScrollView { config }
            | WidgetKind::ListWheelViewport { config }
                if widget_clips(widget) =>
            {
                let clip = compositor.create_clip_rect_with_coverage(
                    Rect::from_origin_size(Offset::ZERO, Size::ZERO),
                    shape_clip_coverage(config.clip_behavior()),
                );
                Self::create_clip_stage(compositor, root, picture, clip)
            }
            WidgetKind::TwoDimensionalScrollView { config }
            | WidgetKind::TwoDimensionalViewport { config }
                if widget_clips(widget) =>
            {
                let clip = compositor.create_clip_rect_with_coverage(
                    Rect::from_origin_size(Offset::ZERO, Size::ZERO),
                    shape_clip_coverage(config.clip_behavior()),
                );
                Self::create_clip_stage(compositor, root, picture, clip)
            }
            // Clip widgets start with zero geometry like scrolling; layout
            // and the update path fill the retained shape from the node
            // size before any flatten can observe it.
            WidgetKind::ClipRect { clip_behavior, .. }
            | WidgetKind::FittedBox { clip_behavior, .. }
                if widget_clips(widget) =>
            {
                let clip = compositor.create_clip_rect_with_coverage(
                    Rect::from_origin_size(Offset::ZERO, Size::ZERO),
                    shape_clip_coverage(*clip_behavior),
                );
                Self::create_clip_stage(compositor, root, picture, clip)
            }
            WidgetKind::ClipRRect { clip_behavior, .. } if widget_clips(widget) => {
                let clip = compositor.create_clip_rrect_with_coverage(
                    RRect::new(
                        Rect::from_origin_size(Offset::ZERO, Size::ZERO),
                        CornerRadii::ZERO,
                    ),
                    shape_clip_coverage(*clip_behavior),
                );
                Self::create_clip_stage(compositor, root, picture, clip)
            }
            WidgetKind::ClipOval { clip_behavior, .. } if widget_clips(widget) => {
                let clip = compositor.create_clip_oval_with_coverage(
                    Rect::from_origin_size(Offset::ZERO, Size::ZERO),
                    shape_clip_coverage(*clip_behavior),
                );
                Self::create_clip_stage(compositor, root, picture, clip)
            }
            WidgetKind::ClipPath { clip_behavior, .. } if widget_clips(widget) => {
                let clip = compositor.create_clip_path_with_coverage(
                    Arc::new(Path::builder().build()),
                    FillRule::NonZero,
                    shape_clip_coverage(*clip_behavior),
                );
                Self::create_clip_stage(compositor, root, picture, clip)
            }
            _ if spec.attachment == AttachmentSpec::OverflowClip => {
                debug_assert!(picture.is_none() && foreground_picture.is_none());
                LayerAttachment::OverflowClip(OverflowClip::default())
            }
            WidgetKind::RepaintBoundary {
                enabled: Some(true),
                ..
            } => {
                let layer = compositor.create_transform(CoreTransform::IDENTITY);
                compositor.set_children(root, [layer]);
                LayerAttachment::Transform { layer }
            }
            WidgetKind::PersistentHeader { .. } | WidgetKind::Translate { .. } => {
                let layer = compositor.create_transform(CoreTransform::translation(Offset::ZERO));
                compositor.set_children(root, [layer]);
                LayerAttachment::Transform { layer }
            }
            WidgetKind::Transform {
                source_matrix: Some(matrix),
                ..
            } if crate::tree::has_planar_perspective(matrix) => {
                let layer = compositor.create_projective_transform(**matrix);
                compositor.set_children(root, [layer]);
                LayerAttachment::Projection { layer }
            }
            WidgetKind::Transform { .. }
            | WidgetKind::InlineScale { .. }
            | WidgetKind::Scale { .. }
            | WidgetKind::Affine { .. }
            | WidgetKind::Rotation { .. }
            | WidgetKind::FittedBox { .. } => {
                let layer = compositor.create_transform(CoreTransform::IDENTITY);
                if let WidgetKind::Transform { filter_quality, .. } = widget {
                    compositor.update_transform_sampling(
                        layer,
                        filter_quality.map(incular_rendering::FilterQuality::matrix_sampling),
                    );
                }
                compositor.set_children(root, [layer]);
                LayerAttachment::Transform { layer }
            }
            WidgetKind::Opacity {
                alpha, controller, ..
            } => {
                let alpha = controller
                    .as_ref()
                    .map_or_else(|| alpha.current(), |controller| controller.opacity());
                let alpha = incular_rendering::flutter_layer_opacity(alpha);
                let layer = (alpha > 0.).then(|| {
                    let layer = compositor.create_opacity(alpha);
                    compositor.set_children(root, [layer]);
                    layer
                });
                LayerAttachment::Opacity { layer }
            }
            WidgetKind::Blur {
                sigma_x,
                sigma_y,
                profile,
                tile_mode,
                sample_bounds,
                enabled: true,
                ..
            } => {
                let layer = compositor
                    .create_blur_with_profile(GaussianBlur::new(*sigma_x, *sigma_y), *profile);
                compositor.update_blur_tile_mode(layer, *tile_mode);
                compositor.update_blur_sample_bounds(layer, *sample_bounds);
                compositor.set_children(root, [layer]);
                LayerAttachment::Blur { layer }
            }
            WidgetKind::ViewportStretch { axis, strength, .. } => {
                let layer = compositor.create_viewport_stretch(*axis, *strength);
                compositor.set_children(root, [layer]);
                LayerAttachment::ViewportStretch { layer }
            }
            WidgetKind::DropShadow {
                offset,
                sigma_x,
                sigma_y,
                color,
                shadow_only,
                ..
            } => {
                let layer = compositor.create_drop_shadow(
                    DropShadowEffect::asymmetric(*offset, *sigma_x, *sigma_y, *color)
                        .shadow_only(*shadow_only),
                );
                compositor.set_children(root, [layer]);
                LayerAttachment::DropShadow { layer }
            }
            WidgetKind::Banner { .. } => match spec.attachment {
                AttachmentSpec::BannerShadow { style, blurred } => LayerAttachment::BannerShadow(
                    Rc::new(BannerShadowLayers::new(compositor, style, blurred)),
                ),
                _ => LayerAttachment::Direct,
            },
            WidgetKind::Text { style, .. } => LayerAttachment::Paragraph(
                // The optional shadow still isolates just the glyph picture.
                crate::utilities::layered_text_shadow(&style.shadows).map(|shadow| {
                    let shadow = text_shadow_effect(shadow).glyph_clear_mask(
                        style.effective_foreground_blend()
                            == incular_text::TextForegroundBlend::Clear,
                    );
                    Box::new(ParagraphLayers {
                        shadow: Some(compositor.create_drop_shadow(shadow)),
                        ..ParagraphLayers::default()
                    })
                }),
            ),
            WidgetKind::TextField(_) => {
                compositor.set_children(root, picture.as_slice());
                LayerAttachment::Editable(Box::default())
            }
            WidgetKind::ImageFilterChain {
                stages, enabled, ..
            } => {
                let mut layers = ImageFilterLayers::default();
                if *enabled {
                    layers.reconcile(compositor, root, stages);
                }
                LayerAttachment::ImageFilterChain(Rc::new(RefCell::new(layers)))
            }
            WidgetKind::ColorFiltered {
                filter,
                source_bounded,
                ..
            } => {
                let layer = compositor.create_color_filter_with_bounds(**filter, *source_bounded);
                compositor.set_children(root, [layer]);
                LayerAttachment::ColorFilter { layer }
            }
            WidgetKind::Image {
                blend_mode,
                source_effects,
                opacity_animation,
                ..
            } if matches!(spec.attachment, AttachmentSpec::RasterEffects(_)) => {
                let mut raster = RasterEffectLayers::default();
                raster.reconcile(
                    compositor,
                    image_raster_sources(
                        *source_effects,
                        *blend_mode,
                        opacity_animation.as_ref().map(untracked_image_opacity),
                    ),
                );
                raster.attach(compositor, root, picture);
                LayerAttachment::RasterEffects(Rc::new(raster))
            }
            WidgetKind::Blend { mode, .. } => {
                let layer = compositor.create_blend(*mode);
                compositor.set_children(root, [layer]);
                LayerAttachment::Blend { layer }
            }
            WidgetKind::ShaderMask {
                blend_mode,
                child: Some(_),
                ..
            } => {
                let layer = compositor.create_shader_mask(
                    Brush::Solid(Color::WHITE),
                    *blend_mode,
                    Size::ZERO,
                    CoreTransform::IDENTITY,
                );
                compositor.set_children(root, [layer]);
                LayerAttachment::ShaderMask { layer }
            }
            WidgetKind::BackdropFilter {
                blur,
                blend_mode,
                enabled,
                matrix,
                backdrop_key,
                child: Some(_),
                ..
            } => {
                let layer = compositor.create_backdrop_filter(*blur, *blend_mode, *enabled);
                compositor.update_backdrop_matrix(layer, *matrix);
                compositor.update_backdrop_key(layer, *backdrop_key);
                compositor.set_children(root, [layer]);
                LayerAttachment::BackdropFilter { layer }
            }
            WidgetKind::AnnotatedRegion {
                annotation, sized, ..
            } => {
                let layer =
                    compositor.create_annotated_region(annotation.clone(), *sized, Size::ZERO);
                compositor.set_children(root, [layer]);
                LayerAttachment::Annotation { layer }
            }
            WidgetKind::CompositedTransformTarget { link, .. } => {
                let layer = compositor.create_leader(link.clone(), Size::ZERO);
                compositor.set_children(root, [layer]);
                LayerAttachment::Leader { layer }
            }
            WidgetKind::CompositedTransformFollower {
                link,
                show_when_unlinked,
                offset,
                target_anchor,
                follower_anchor,
                ..
            } => {
                let layer = compositor.create_follower(FollowerLayer {
                    link: link.clone(),
                    show_when_unlinked: *show_when_unlinked,
                    offset: *offset,
                    target_anchor: *target_anchor,
                    follower_anchor: *follower_anchor,
                    size: Size::ZERO,
                });
                compositor.set_children(root, [layer]);
                LayerAttachment::Follower { layer }
            }
            _ => {
                compositor.set_children(
                    root,
                    picture
                        .into_iter()
                        .chain(foreground_picture)
                        .collect::<LayerList>(),
                );
                LayerAttachment::Direct
            }
        };
        Self {
            root,
            picture,
            foreground_picture,
            #[cfg(debug_assertions)]
            debug_foreground: None,
            #[cfg(debug_assertions)]
            debug_image_filter: None,
            attachment,
            scroll_stretch: None,
            scrollbar_thumb: None,
            layout_overflow: Cell::new(false),
            clip_geometry: caches_clip_geometry.then(|| Rc::new(RefCell::new(None))),
        }
    }

    /// Attaches a fresh clip stage under `root`: the clip layer owns the
    /// shape, the content transform positions children inside it.
    fn create_clip_stage(
        compositor: &mut LayerTree,
        root: LayerId,
        picture: Option<LayerId>,
        clip: LayerId,
    ) -> LayerAttachment {
        let content = compositor.create_transform(CoreTransform::translation(Offset::ZERO));
        compositor.set_children(
            root,
            std::iter::once(clip).chain(picture).collect::<LayerList>(),
        );
        compositor.set_children(clip, [content]);
        LayerAttachment::Clip {
            clip,
            content,
            overflow_active: Cell::new(None),
        }
    }

    fn spec(&self) -> LayerSpec {
        let attachment = match self.attachment {
            LayerAttachment::Direct => AttachmentSpec::Direct,
            LayerAttachment::Transform { .. } => AttachmentSpec::Transform,
            LayerAttachment::Projection { .. } => AttachmentSpec::Projection,
            LayerAttachment::Clip { .. } => AttachmentSpec::Clip,
            LayerAttachment::OverflowClip(_) => AttachmentSpec::OverflowClip,
            LayerAttachment::Opacity { .. } => AttachmentSpec::Opacity,
            LayerAttachment::Blur { .. } => AttachmentSpec::Blur,
            LayerAttachment::ViewportStretch { .. } => AttachmentSpec::ViewportStretch,
            LayerAttachment::DropShadow { .. } => AttachmentSpec::DropShadow,
            LayerAttachment::BannerShadow(ref layers) => AttachmentSpec::BannerShadow {
                style: layers.style,
                blurred: layers.blur.is_some(),
            },
            LayerAttachment::Paragraph(_) => AttachmentSpec::Paragraph {
                shadow: self.shadow().is_some(),
            },
            LayerAttachment::Editable(_) => AttachmentSpec::Editable,
            LayerAttachment::ColorFilter { .. } => AttachmentSpec::ColorFilter,
            LayerAttachment::ImageFilterChain(_) => AttachmentSpec::ImageFilterChain,
            LayerAttachment::Blend { .. } => AttachmentSpec::Blend,
            LayerAttachment::RasterEffects(ref layers) => {
                AttachmentSpec::RasterEffects(layers.flags())
            }
            LayerAttachment::ShaderMask { .. } => AttachmentSpec::ShaderMask,
            LayerAttachment::BackdropFilter { .. } => AttachmentSpec::BackdropFilter,
            LayerAttachment::Annotation { .. } => AttachmentSpec::Annotation,
            LayerAttachment::Leader { .. } => AttachmentSpec::Leader,
            LayerAttachment::Follower { .. } => AttachmentSpec::Follower,
        };
        LayerSpec {
            picture: self.picture.is_some(),
            foreground_picture: self.foreground_picture.is_some(),
            attachment,
        }
    }

    pub(crate) fn structure_matches(&self, widget: &WidgetKind) -> bool {
        let mut spec = self.spec();
        if matches!(widget, WidgetKind::TwoDimensionalScrollView { .. }) {
            // This small foreground picture depends on an active glow, not
            // on the widget descriptor or the viewport's clip configuration.
            spec.picture = false;
        }
        if matches!(widget, WidgetKind::Button(_)) {
            // Nor does the focus ring: see `ensure_focus_ring_picture`.
            spec.foreground_picture = false;
        }
        spec == LayerSpec::for_widget(widget)
    }

    pub(crate) fn owned_ids(&self) -> [Option<LayerId>; 8] {
        if let Some(layers) = self.paragraph() {
            let fade = layers.fade.as_ref();
            return [
                Some(self.root),
                self.picture,
                layers.shadow,
                fade.map(|fade| fade.mask),
                fade.map(|fade| fade.clip).or(layers.clip),
                fade.map(|fade| fade.selection),
                None,
                None,
            ];
        }
        if let LayerAttachment::RasterEffects(layers) = &self.attachment {
            return [
                Some(self.root),
                self.picture,
                layers.filter,
                layers.opacity,
                layers.blend,
                None,
                None,
                None,
            ];
        }
        if let LayerAttachment::Editable(layers) = &self.attachment {
            let EditableLayers { handles, inline } = **layers;
            return [
                Some(self.root),
                self.picture,
                self.foreground_picture,
                handles[0],
                handles[1],
                inline.map(|layers| layers.transform),
                inline.and_then(|layers| layers.clip),
                None,
            ];
        }
        let (attachment_a, attachment_b) = match self.attachment {
            LayerAttachment::Direct | LayerAttachment::ImageFilterChain(_) => (None, None),
            LayerAttachment::Clip { clip, content, .. } => (Some(clip), Some(content)),
            LayerAttachment::OverflowClip(ref clip) => (clip.layer.get(), None),
            ref attachment => (attachment.primary_layer(), None),
        };
        [
            Some(self.root),
            self.picture,
            self.foreground_picture,
            attachment_a,
            attachment_b,
            None,
            None,
            None,
        ]
    }

    pub(crate) fn visit_image_filter_layer_ids(&self, mut visit: impl FnMut(LayerId)) {
        if let LayerAttachment::ImageFilterChain(layers) = &self.attachment {
            layers.borrow().ids().for_each(&mut visit);
        }
    }

    /// Rebuilds only this render node's owned layer structure when the
    /// declarative compositor spec changes. The root transform ID remains
    /// stable so parent topology and render identity never need rewriting.
    pub(crate) fn reconcile_structure(
        &mut self,
        compositor: &mut LayerTree,
        widget: &WidgetKind,
    ) -> bool {
        if self.structure_matches(widget) {
            return false;
        }

        if let WidgetKind::Image {
            image,
            blend_mode,
            source_effects,
            opacity_animation,
            ..
        } = widget
        {
            // Keep the picture and unchanged stages by identity even when
            // a new tint, opacity, or blend stage must be inserted.
            let mut raster = match std::mem::replace(&mut self.attachment, LayerAttachment::Direct)
            {
                LayerAttachment::RasterEffects(layers) => layers,
                _ => Rc::new(RasterEffectLayers::default()),
            };
            let source = if image.is_some() {
                image_raster_sources(
                    *source_effects,
                    *blend_mode,
                    opacity_animation.as_ref().map(untracked_image_opacity),
                )
            } else {
                RasterPaintSources {
                    blend: None,
                    filter: None,
                    opacity: None,
                }
            };
            Rc::make_mut(&mut raster).reconcile(compositor, source);
            if raster.flags() != 0 {
                self.attachment = LayerAttachment::RasterEffects(raster);
            }
            return true;
        }
        self.remove_owned_except_root(compositor);
        let fresh = Self::create(compositor, widget);
        compositor.remove(fresh.root);
        self.picture = fresh.picture;
        self.foreground_picture = fresh.foreground_picture;
        self.attachment = fresh.attachment;
        if let LayerAttachment::Clip { clip, .. }
        | LayerAttachment::Transform { layer: clip }
        | LayerAttachment::Projection { layer: clip } = self.attachment
        {
            // The temporary root is gone. A clip or transform stage gets
            // its children on the content layer, so bind the fresh stage
            // to the retained root here as well.
            compositor.set_children(
                self.root,
                std::iter::once(clip)
                    .chain(self.picture)
                    .collect::<LayerList>(),
            );
        }
        true
    }

    fn remove_owned_except_root(&mut self, compositor: &mut LayerTree) {
        // Outer layers go first: a layer whose parent is gone needs no search
        // for its commands in the published scene.
        if let LayerAttachment::Clip { clip, .. } = &self.attachment {
            compositor.remove(*clip);
        }
        if let LayerAttachment::OverflowClip(clip) = &self.attachment
            && let Some(clip) = clip.layer.take()
        {
            compositor.remove(clip);
        }
        if let Some(stretch) = self.scroll_stretch.take() {
            match &*stretch {
                ScrollStretchLayers::Single(layer) => compositor.remove(*layer),
                ScrollStretchLayers::Grid(grid) => grid.borrow_mut().remove_owned(compositor),
            }
        }
        if let Some(thumb) = self.scrollbar_thumb.take() {
            compositor.remove(thumb.picture);
            compositor.remove(thumb.transform);
        }
        #[cfg(debug_assertions)]
        if let Some(filter) = self.debug_image_filter.take() {
            compositor.remove(filter);
        }
        #[cfg(debug_assertions)]
        if let Some(debug) = self.debug_foreground.take() {
            debug.remove(compositor);
        }
        if let Some(picture) = self.picture.take() {
            compositor.remove(picture);
        }
        if let Some(picture) = self.foreground_picture.take() {
            compositor.remove(picture);
        }
        match std::mem::replace(&mut self.attachment, LayerAttachment::Direct) {
            LayerAttachment::Direct => {}
            LayerAttachment::BannerShadow(layers) => layers.remove(compositor),
            LayerAttachment::Editable(layers) => {
                let EditableLayers { handles, inline } = *layers;
                if let Some(inline) = inline {
                    if let Some(clip) = inline.clip {
                        compositor.remove(clip);
                    }
                    compositor.remove(inline.transform);
                }
                for handle in handles.into_iter().flatten() {
                    compositor.remove(handle);
                }
            }
            LayerAttachment::Clip { content, .. } => compositor.remove(content),
            LayerAttachment::OverflowClip(_) => {}
            LayerAttachment::Paragraph(None) => {}
            LayerAttachment::Paragraph(Some(layers)) => {
                let ParagraphLayers {
                    shadow,
                    fade,
                    clip,
                    handle_leaders,
                } = *layers;
                for (_, handle) in handle_leaders.as_deref().into_iter().flatten() {
                    compositor.remove(*handle);
                }
                if let Some(clip) = clip {
                    compositor.remove(clip);
                }
                if let Some(shadow) = shadow {
                    compositor.remove(shadow);
                }
                if let Some(fade) = fade {
                    compositor.remove(fade.mask);
                    compositor.remove(fade.clip);
                    compositor.remove(fade.selection);
                }
            }
            LayerAttachment::RasterEffects(layers) => {
                for stage in layers.ids().into_iter().flatten() {
                    compositor.remove(stage);
                }
            }
            LayerAttachment::ImageFilterChain(layers) => {
                for layer in layers.borrow().ids() {
                    compositor.remove(layer);
                }
            }
            LayerAttachment::Opacity { layer: None } => {}
            attachment => {
                compositor.remove(attachment.primary_layer().expect("attachment layer"));
            }
        }
    }

    pub(crate) fn clip(&self) -> Option<LayerId> {
        match self.attachment {
            LayerAttachment::Clip { clip, .. } => Some(clip),
            _ => None,
        }
    }
    /// Whether the widget clips its content, at least while that overflows.
    #[cfg(feature = "devtools")]
    pub(crate) fn may_clip(&self) -> bool {
        matches!(
            self.attachment,
            LayerAttachment::Clip { .. } | LayerAttachment::OverflowClip(_)
        )
    }
    pub(crate) fn content(&self) -> Option<LayerId> {
        match self.attachment {
            LayerAttachment::Clip { content, .. } => Some(content),
            LayerAttachment::Transform { layer } => Some(layer),
            _ => None,
        }
    }
    /// Places stretch outside the scroll translation, in viewport
    /// coordinates. Allocate only on first pull; zero strength bypasses
    /// the effect without detaching the viewport's retained content.
    pub(crate) fn update_scroll_stretch(
        &mut self,
        compositor: &mut LayerTree,
        size: Size,
        stretch: Option<(Axis, f32)>,
    ) -> bool {
        let (axis, strength) = stretch.unwrap_or((Axis::Vertical, 0.));
        if let Some(layer) = self.single_scroll_stretch() {
            return compositor.update_viewport_stretch(layer, axis, strength, size);
        }
        if strength == 0. {
            return false;
        }
        let Some(content) = self.content() else {
            return false;
        };
        let active_clip = match &self.attachment {
            LayerAttachment::Clip {
                clip,
                overflow_active,
                ..
            } if overflow_active.get().unwrap_or(true) => Some(*clip),
            _ => None,
        };
        let parent = active_clip.unwrap_or(self.root);
        let mut siblings = compositor
            .layer(parent)
            .expect("live viewport layer")
            .1
            .to_vec();
        let index = siblings
            .iter()
            .position(|layer| *layer == content)
            .expect("viewport content is attached");
        let stretch = compositor.create_viewport_stretch(axis, strength);
        // Attach the wrapper before moving its child. Linked layers and
        // composition callbacks must not see the content detach on a pull.
        siblings.insert(index, stretch);
        compositor.set_children(parent, siblings);
        compositor.set_children(stretch, [content]);
        compositor.update_viewport_stretch(stretch, axis, strength, size);
        self.scroll_stretch = Some(Rc::new(ScrollStretchLayers::Single(stretch)));
        true
    }

    /// Places a scroll view's scrollbar thumb, creating its layers on first
    /// paint. A thumb that only moves changes one translation; `None` keeps
    /// the layers with an empty picture so a fade cycle does not reattach.
    pub(crate) fn update_scrollbar_thumb(
        &mut self,
        compositor: &mut LayerTree,
        thumb: Option<ScrollbarThumbPaint>,
    ) {
        let Some(paint) = thumb else {
            if let Some(layers) = &mut self.scrollbar_thumb
                && layers.drawn.take().is_some()
            {
                compositor.update_picture_if_changed(
                    layers.picture,
                    &DisplayList::new(),
                    Rect::from_origin_size(Offset::ZERO, Size::ZERO),
                );
            }
            return;
        };
        let layers = match &mut self.scrollbar_thumb {
            Some(layers) => layers,
            None => {
                let picture = compositor.create_picture(
                    DisplayList::new(),
                    Rect::from_origin_size(Offset::ZERO, Size::ZERO),
                );
                let transform =
                    compositor.create_transform(CoreTransform::translation(paint.rect.origin));
                compositor.set_children(transform, [picture]);
                // Above the view's picture, below diagnostics painted over it.
                let mut children = compositor
                    .layer(self.root)
                    .expect("live scroll view layer")
                    .1
                    .to_vec();
                let index = self
                    .picture
                    .and_then(|picture| children.iter().position(|child| *child == picture))
                    .map_or(children.len(), |index| index + 1);
                children.insert(index, transform);
                compositor.set_children(self.root, children);
                self.scrollbar_thumb.insert(Box::new(ScrollbarThumbLayers {
                    transform,
                    picture,
                    drawn: None,
                }))
            }
        };
        compositor.update_transform(
            layers.transform,
            CoreTransform::translation(paint.rect.origin),
        );
        let shape = (paint.rect.size, paint.color);
        if layers.drawn.replace(shape) == Some(shape) {
            return;
        }
        let bounds = Rect::from_origin_size(Offset::ZERO, paint.rect.size);
        let mut picture = DisplayList::new();
        picture.push(incular_rendering::PaintCommand::Rect {
            rect: bounds,
            color: paint.color,
        });
        compositor.update_picture_if_changed(layers.picture, &picture, bounds);
    }

    pub(crate) fn opacity(&self) -> Option<LayerId> {
        match self.attachment {
            LayerAttachment::Opacity { layer } => layer,
            _ => None,
        }
    }
    pub(crate) fn set_opacity_layer(&mut self, next: Option<LayerId>) {
        let LayerAttachment::Opacity { layer } = &mut self.attachment else {
            unreachable!("only an opacity render can change its opacity layer")
        };
        *layer = next;
    }
    pub(crate) fn blur(&self) -> Option<LayerId> {
        match self.attachment {
            LayerAttachment::Blur { layer } => Some(layer),
            _ => None,
        }
    }
    pub(crate) fn viewport_stretch(&self) -> Option<LayerId> {
        match self.attachment {
            LayerAttachment::ViewportStretch { layer } => Some(layer),
            _ => None,
        }
    }
    pub(crate) fn shadow(&self) -> Option<LayerId> {
        match self.attachment {
            LayerAttachment::DropShadow { layer } => Some(layer),
            LayerAttachment::Paragraph(Some(ref layers)) => layers.shadow,
            _ => None,
        }
    }

    /// The layers around a text's picture, if it has any.
    fn paragraph(&self) -> Option<&ParagraphLayers> {
        match &self.attachment {
            LayerAttachment::Paragraph(layers) => layers.as_deref(),
            _ => None,
        }
    }

    /// Moves editable inline children with the text viewport without
    /// relaying out the editor or restacking the editor's own picture.
    pub(crate) fn update_editable_inline_layers(
        &mut self,
        compositor: &mut LayerTree,
        geometry: Option<(Offset, Option<(Rect, Clip)>)>,
    ) -> bool {
        let LayerAttachment::Editable(layers) = &mut self.attachment else {
            return false;
        };
        let inline = &mut layers.inline;
        let Some((offset, clip)) = geometry else {
            if let Some(layers) = inline.take() {
                if let Some(clip) = layers.clip {
                    compositor.remove(clip);
                }
                compositor.remove(layers.transform);
                return true;
            }
            return false;
        };
        let mut changed = inline.is_none();
        let layers = inline.get_or_insert_with(|| EditableInlineLayers {
            transform: compositor.create_transform(CoreTransform::translation(offset)),
            clip: None,
        });
        compositor.update_transform(layers.transform, CoreTransform::translation(offset));
        match (layers.clip, clip) {
            (Some(id), Some((bounds, behavior))) => {
                compositor.update_clip(id, bounds);
                compositor.update_clip_rect_coverage(id, shape_clip_coverage(behavior));
            }
            (None, Some((bounds, behavior))) => {
                layers.clip = Some(
                    compositor
                        .create_clip_rect_with_coverage(bounds, shape_clip_coverage(behavior)),
                );
                changed = true;
            }
            (Some(id), None) => {
                compositor.remove(id);
                layers.clip = None;
                changed = true;
            }
            (None, None) => {}
        }
        changed
    }

    pub(crate) fn update_editable_handle_leaders(
        &mut self,
        compositor: &mut LayerTree,
        links: Option<&[incular_rendering::LayerLink; 2]>,
        positions: [Option<Offset>; 2],
    ) -> bool {
        let LayerAttachment::Editable(layers) = &mut self.attachment else {
            return false;
        };
        let mut reconnect = false;
        for (index, (layer, position)) in layers.handles.iter_mut().zip(positions).enumerate() {
            let pair = links.map(|links| &links[index]).zip(position);
            match (*layer, pair) {
                (Some(id), Some((link, position))) => {
                    compositor.update_leader(id, link.clone(), Size::ZERO);
                    compositor.update_leader_offset(id, position);
                }
                (None, Some((link, position))) => {
                    *layer = Some(compositor.create_leader_at(link.clone(), Size::ZERO, position));
                    reconnect = true;
                }
                (Some(id), None) => {
                    compositor.remove(id);
                    *layer = None;
                    reconnect = true;
                }
                (None, None) => {}
            }
        }
        reconnect
    }

    pub(crate) fn paragraph_handle_layer_ids(&self) -> impl Iterator<Item = LayerId> + '_ {
        let handles = self
            .paragraph()
            .and_then(|layers| layers.handle_leaders.as_deref());
        handles.into_iter().flatten().map(|(_, layer)| *layer)
    }

    pub(crate) fn update_paragraph_handle_leaders(
        &mut self,
        compositor: &mut LayerTree,
        endpoints: Vec<(incular_rendering::LayerLink, Offset)>,
    ) -> bool {
        let LayerAttachment::Paragraph(layers) = &mut self.attachment else {
            return false;
        };
        if layers.is_none() && endpoints.is_empty() {
            return false;
        }
        let handle_leaders = &mut layers.get_or_insert_default().handle_leaders;
        let previous = handle_leaders.as_deref().map_or(&[][..], Vec::as_slice);
        if previous.len() == endpoints.len()
            && previous
                .iter()
                .zip(&endpoints)
                .all(|((old, _), (link, _))| old == link)
        {
            for ((_, id), (_, offset)) in previous.iter().zip(endpoints) {
                compositor.update_leader_offset(*id, offset);
            }
            return false;
        }
        let mut previous = handle_leaders
            .take()
            .map_or_else(Vec::new, Rc::unwrap_or_clone);
        let mut next = Vec::with_capacity(endpoints.len());
        for (link, offset) in endpoints {
            let id = match previous.iter().position(|(old, _)| *old == link) {
                Some(index) => {
                    let (_, id) = previous.swap_remove(index);
                    compositor.update_leader_offset(id, offset);
                    id
                }
                None => compositor.create_leader_at(link.clone(), Size::ZERO, offset),
            };
            next.push((link, id));
        }
        for (_, id) in previous {
            compositor.remove(id);
        }
        *handle_leaders = (!next.is_empty()).then(|| Rc::new(next));
        true
    }

    pub(crate) fn paragraph_selection_picture(&self) -> Option<LayerId> {
        let fade = self.paragraph()?.fade.as_ref()?;
        Some(fade.selection)
    }

    /// Changes the retained clip for glyphs, shadows, and inline children.
    /// Fade additionally masks the clipped text separately from its selection.
    /// Returns whether children must reconnect through a different topology.
    pub(crate) fn update_paragraph_overflow(
        &mut self,
        compositor: &mut LayerTree,
        needs_clip: bool,
        brush: Option<Brush>,
        size: Size,
    ) -> bool {
        let LayerAttachment::Paragraph(layers) = &mut self.attachment else {
            return false;
        };
        if layers.is_none() && !needs_clip && brush.is_none() {
            return false;
        }
        let ParagraphLayers { fade, clip, .. } = &mut **layers.get_or_insert_default();
        let bounds = Rect::from_origin_size(Offset::ZERO, size);
        let Some(brush) = brush else {
            let mut reconnect = false;
            if let Some(old) = fade.take() {
                compositor.remove(old.mask);
                compositor.remove(old.clip);
                compositor.remove(old.selection);
                reconnect = true;
            }
            match (needs_clip, *clip) {
                (true, Some(layer)) => {
                    compositor.update_clip(layer, bounds);
                }
                (true, None) => {
                    *clip = Some(compositor.create_clip_rect(bounds));
                    reconnect = true;
                }
                (false, Some(layer)) => {
                    compositor.remove(layer);
                    *clip = None;
                    reconnect = true;
                }
                (false, None) => {}
            }
            return reconnect;
        };
        if let Some(layer) = clip.take() {
            compositor.remove(layer);
        }
        let mode = incular_rendering::BlendMode::Modulate;
        if let Some(existing) = fade {
            compositor.update_clip(existing.clip, bounds);
            compositor.update_shader_mask(
                existing.mask,
                brush,
                mode,
                size,
                CoreTransform::IDENTITY,
            );
            return false;
        }
        let clip = compositor.create_clip_rect(bounds);
        let mask = compositor.create_shader_mask(brush, mode, size, CoreTransform::IDENTITY);
        let selection = compositor.create_picture(DisplayList::new(), bounds);
        *fade = Some(Rc::new(ParagraphFadeLayers {
            mask,
            clip,
            selection,
        }));
        true
    }

    pub(crate) fn color_filter(&self) -> Option<LayerId> {
        match self.attachment {
            LayerAttachment::ColorFilter { layer } => Some(layer),
            _ => None,
        }
    }
    pub(crate) fn blend(&self) -> Option<LayerId> {
        match self.attachment {
            LayerAttachment::Blend { layer } => Some(layer),
            _ => None,
        }
    }
    pub(crate) fn shader_mask(&self) -> Option<LayerId> {
        match self.attachment {
            LayerAttachment::ShaderMask { layer } => Some(layer),
            _ => None,
        }
    }
    pub(crate) fn backdrop_filter(&self) -> Option<LayerId> {
        match self.attachment {
            LayerAttachment::BackdropFilter { layer } => Some(layer),
            _ => None,
        }
    }
    pub(crate) fn update_from_kind(
        &self,
        compositor: &mut LayerTree,
        kind: &RenderKind,
        size: Size,
        content_transform: Option<CoreTransform>,
    ) {
        if matches!(
            self.attachment,
            LayerAttachment::Clip { .. } | LayerAttachment::OverflowClip(_)
        ) {
            self.apply_clip(compositor, kind, size);
            if let (Some(layer), Some(transform)) = (self.content(), content_transform) {
                compositor.update_transform(layer, transform);
            }
            return;
        }
        match (&self.attachment, kind) {
            (
                LayerAttachment::ImageFilterChain(layers),
                RenderKind::ImageFilterChain { stages, enabled },
            ) => {
                layers.borrow_mut().reconcile(
                    compositor,
                    self.root,
                    if *enabled { stages.as_ref() } else { &[] },
                );
            }
            (
                LayerAttachment::Blur { layer },
                RenderKind::Blur {
                    sigma_x,
                    sigma_y,
                    profile,
                    tile_mode,
                    sample_bounds,
                    ..
                },
            ) => {
                compositor.update_blur(*layer, GaussianBlur::new(*sigma_x, *sigma_y));
                compositor.update_blur_profile(*layer, *profile);
                compositor.update_blur_tile_mode(*layer, *tile_mode);
                compositor.update_blur_sample_bounds(*layer, *sample_bounds);
            }
            (
                LayerAttachment::ViewportStretch { layer },
                RenderKind::ViewportStretch { axis, strength },
            ) => {
                compositor.update_viewport_stretch(*layer, *axis, *strength, size);
            }
            (
                LayerAttachment::DropShadow { layer },
                RenderKind::DropShadow {
                    offset,
                    sigma_x,
                    sigma_y,
                    color,
                    shadow_only,
                    ..
                },
            ) => {
                compositor.update_drop_shadow(
                    *layer,
                    DropShadowEffect::asymmetric(*offset, *sigma_x, *sigma_y, *color)
                        .shadow_only(*shadow_only),
                );
            }
            (LayerAttachment::Paragraph(Some(layers)), RenderKind::Text { style, .. }) => {
                let Some(layer) = layers.shadow else {
                    return;
                };
                // The resolved style may have dropped the blurred shadow the
                // widget declared; a transparent effect then draws nothing.
                compositor.update_drop_shadow(
                    layer,
                    crate::utilities::layered_text_shadow(&style.shadows).map_or_else(
                        || DropShadowEffect::asymmetric(Offset::ZERO, 0.0, 0.0, Color::TRANSPARENT),
                        |shadow| {
                            text_shadow_effect(shadow).glyph_clear_mask(
                                style.effective_foreground_blend()
                                    == incular_text::TextForegroundBlend::Clear,
                            )
                        },
                    ),
                );
            }
            (
                LayerAttachment::BannerShadow(layers),
                RenderKind::Banner {
                    location,
                    layout_direction,
                    shadow,
                    ..
                },
            ) => {
                let geometry =
                    crate::utilities::banner_geometry(size, *location, *layout_direction);
                layers.update(compositor, geometry, *shadow);
            }
            (
                LayerAttachment::ColorFilter { layer },
                RenderKind::ColorFiltered {
                    filter,
                    source_bounded,
                    ..
                },
            ) => {
                compositor.update_color_filter(*layer, **filter);
                compositor.set_color_filter_source_bounded(*layer, *source_bounded);
            }
            (LayerAttachment::Blend { layer }, RenderKind::Blend { mode }) => {
                compositor.update_blend(*layer, *mode);
            }
            (
                LayerAttachment::RasterEffects(layers),
                RenderKind::Image {
                    blend_mode,
                    source_effects,
                    ..
                },
            ) => layers.update(compositor, source_effects.raster_paint_sources(*blend_mode)),
            (LayerAttachment::ShaderMask { layer }, RenderKind::ShaderMask { blend_mode, .. }) => {
                compositor.update_shader_mask_blend(*layer, *blend_mode);
            }
            (
                LayerAttachment::BackdropFilter { layer },
                RenderKind::BackdropFilter {
                    blur,
                    blend_mode,
                    enabled,
                    matrix,
                    filter_config,
                    backdrop_key,
                },
            ) => {
                compositor.update_backdrop_filter(*layer, *blur, *blend_mode, *enabled);
                compositor.update_backdrop_matrix(*layer, *matrix);
                sync_backdrop_config(compositor, *layer, *enabled, filter_config.as_deref(), size);
                compositor.update_backdrop_key(*layer, *backdrop_key);
            }
            (
                LayerAttachment::Annotation { layer },
                RenderKind::AnnotatedRegion { annotation, sized },
            ) => {
                compositor.update_annotated_region(*layer, annotation.clone(), *sized, size);
            }
            (LayerAttachment::Leader { layer }, RenderKind::Leader { link }) => {
                compositor.update_leader(*layer, link.clone(), size);
            }
            (
                LayerAttachment::Follower { layer },
                RenderKind::Follower {
                    link,
                    show_when_unlinked,
                    offset,
                    target_anchor,
                    follower_anchor,
                },
            ) => {
                compositor.update_follower(
                    *layer,
                    FollowerLayer {
                        link: link.clone(),
                        show_when_unlinked: *show_when_unlinked,
                        offset: *offset,
                        target_anchor: *target_anchor,
                        follower_anchor: *follower_anchor,
                        size,
                    },
                );
            }
            (LayerAttachment::Projection { layer }, _) => {
                if let Some(matrix) = kind.paint_projective_content(size) {
                    compositor.update_projective_transform(*layer, matrix);
                }
            }
            (LayerAttachment::Transform { layer }, _) => {
                if let Some(transform) = content_transform {
                    compositor.update_transform(*layer, kind.paint_affine_content(transform));
                }
                // Flutter `Transform.filterQuality`. Scale and rotation
                // transitions apply theirs only while animating, which the
                // compositor update decides.
                if let RenderKind::Transform { filter_quality, .. } = kind {
                    compositor.update_transform_sampling(
                        *layer,
                        filter_quality.map(incular_rendering::FilterQuality::matrix_sampling),
                    );
                }
            }
            _ => {}
        }
    }

    /// Returns whether the content moved.
    pub(crate) fn update_layout_geometry(
        &self,
        compositor: &mut LayerTree,
        kind: &RenderKind,
        size: Size,
        content_transform: Option<CoreTransform>,
    ) -> bool {
        // Clip geometry follows the measured size here; option changes
        // take the same path through `update_from_kind`, so neither needs
        // layout beyond measuring.
        self.apply_clip(compositor, kind, size);
        let moved = if let Some(content) = self.content()
            && let Some(transform) = content_transform
        {
            compositor.update_transform(content, kind.paint_affine_content(transform))
        } else {
            false
        };
        match (&self.attachment, kind) {
            (LayerAttachment::Projection { layer }, _) => {
                if let Some(matrix) = kind.paint_projective_content(size) {
                    compositor.update_projective_transform(*layer, matrix);
                }
            }
            (
                LayerAttachment::BannerShadow(layers),
                RenderKind::Banner {
                    location,
                    layout_direction,
                    shadow,
                    ..
                },
            ) => {
                let geometry =
                    crate::utilities::banner_geometry(size, *location, *layout_direction);
                layers.update(compositor, geometry, *shadow);
            }
            (
                LayerAttachment::BackdropFilter { layer },
                RenderKind::BackdropFilter {
                    enabled,
                    filter_config,
                    backdrop_key,
                    ..
                },
            ) => {
                // The first layout may paint directly without a separate
                // compositor tick. Use the key resolved in the mounted scope.
                compositor.update_backdrop_key(*layer, *backdrop_key);
                sync_backdrop_config(compositor, *layer, *enabled, filter_config.as_deref(), size);
            }
            (
                LayerAttachment::Annotation { layer },
                RenderKind::AnnotatedRegion { annotation, sized },
            ) => {
                compositor.update_annotated_region(*layer, annotation.clone(), *sized, size);
            }
            (LayerAttachment::Leader { layer }, RenderKind::Leader { .. }) => {
                compositor.update_leader_size(*layer, size);
            }
            (
                LayerAttachment::Follower { layer },
                RenderKind::Follower {
                    link,
                    show_when_unlinked,
                    offset,
                    target_anchor,
                    follower_anchor,
                },
            ) => {
                compositor.update_follower(
                    *layer,
                    FollowerLayer {
                        link: link.clone(),
                        show_when_unlinked: *show_when_unlinked,
                        offset: *offset,
                        target_anchor: *target_anchor,
                        follower_anchor: *follower_anchor,
                        size,
                    },
                );
            }
            _ => {}
        }
        moved
    }

    /// Attaches `child_layers` under this node's layers. Leaves in the
    /// list whatever it was used for; the caller only reuses its storage.
    pub(crate) fn set_render_children(
        &self,
        compositor: &mut LayerTree,
        kind: &RenderKind,
        child_layers: &mut Vec<LayerId>,
        editable_overlay: Option<LayerId>,
    ) {
        self.set_render_contents(compositor, kind, child_layers, editable_overlay);
        // These diagnostics paint after the render object's own content,
        // including special paragraph clip/fade and effect attachments.
        // Do not put their geometry inside that object's effect layer.
        #[cfg(debug_assertions)]
        if !matches!(kind, RenderKind::Visibility { visible: false, .. })
            && let Some(debug) = self.debug_foreground_picture()
            && let Some((_, children)) = compositor.layer(self.root)
            && !children.contains(&debug)
        {
            let mut children = children.to_vec();
            children.push(debug);
            compositor.set_children(self.root, children);
        }
    }

    fn set_render_contents(
        &self,
        compositor: &mut LayerTree,
        kind: &RenderKind,
        child_layers: &mut Vec<LayerId>,
        editable_overlay: Option<LayerId>,
    ) {
        #[cfg(debug_assertions)]
        if let Some(filter) = self.debug_image_filter {
            debug_assert!(matches!(kind, RenderKind::Image { .. }) && child_layers.is_empty());
            if let LayerAttachment::RasterEffects(layers) = &self.attachment {
                layers.attach(compositor, filter, self.picture);
            } else {
                compositor.set_children(filter, self.picture.as_slice());
            }
            compositor.set_children(self.root, [filter]);
            return;
        }
        if matches!(kind, RenderKind::Visibility { visible: false, .. }) {
            // Disconnect cached child pictures as well as skipping new paint.
            // The retained layers remain owned and reconnect when shown.
            child_layers.clear();
            compositor.set_children(self.root, child_layers);
            return;
        }
        if matches!(kind, RenderKind::Banner { .. }) {
            if let LayerAttachment::BannerShadow(layers) = &self.attachment {
                child_layers.push(layers.transform);
            }
            child_layers.extend(self.picture);
            compositor.set_children(self.root, child_layers);
            return;
        }
        if matches!(kind, RenderKind::Text { .. }) {
            let layers = child_layers;
            let picture = self.picture.map(|picture| {
                if let Some(shadow) = self.shadow() {
                    compositor.set_children(shadow, [picture]);
                    shadow
                } else {
                    picture
                }
            });
            if let Some(picture) = picture {
                // Flutter paints shaped text and its selection before the
                // separately retained inline children.
                layers.insert(0, picture);
            }
            let paragraph = self.paragraph();
            if let Some(fade) = paragraph.and_then(|layers| layers.fade.as_ref()) {
                compositor.set_children(fade.clip, layers);
                compositor.set_children(fade.mask, [fade.clip]);
                compositor.set_children(
                    self.root,
                    [fade.selection, fade.mask]
                        .into_iter()
                        .chain(self.paragraph_handle_layer_ids())
                        .collect::<LayerList>(),
                );
            } else if let Some(clip) = paragraph.and_then(|layers| layers.clip) {
                compositor.set_children(clip, layers);
                compositor.set_children(
                    self.root,
                    std::iter::once(clip)
                        .chain(self.paragraph_handle_layer_ids())
                        .collect::<LayerList>(),
                );
            } else {
                layers.extend(self.paragraph_handle_layer_ids());
                compositor.set_children(self.root, layers);
            }
            return;
        }
        if let Some(grid) = self.grid_stretch() {
            let grid = grid.borrow();
            let content = self
                .content()
                .or(grid.direct_content)
                .expect("live grid content");
            compositor.set_children(content, child_layers);
            return;
        }
        match self.attachment {
            LayerAttachment::Opacity { layer: None } => {
                // The render child stays live for layout and hit testing.
                child_layers.clear();
                compositor.set_children(self.root, child_layers);
            }
            LayerAttachment::Direct | LayerAttachment::Editable(_) => {
                let EditableLayers { handles, inline } = match &self.attachment {
                    LayerAttachment::Editable(layers) => **layers,
                    _ => EditableLayers::default(),
                };
                if let Some(inline) = inline {
                    // Portals are viewport accessories, not inline spans:
                    // keep their origin and layers outside text scroll/clip.
                    let overlay = editable_overlay.and_then(|layer| {
                        let slot = child_layers.iter().position(|child| *child == layer)?;
                        Some(child_layers.remove(slot))
                    });
                    compositor.set_children(inline.transform, &*child_layers);
                    child_layers.clear();
                    if let Some(clip) = inline.clip {
                        compositor.set_children(clip, [inline.transform]);
                        child_layers.push(clip);
                    } else {
                        child_layers.push(inline.transform);
                    }
                    child_layers.extend(overlay);
                }
                let paint_after_children = matches!(
                    kind,
                    RenderKind::Decorated {
                        paint_position: crate::DecorationPosition::Foreground,
                        ..
                    } | RenderKind::TwoDimensionalScrollView { .. }
                );
                // Built in the children's own list, so an unchanged node
                // allocates nothing.
                let layers = child_layers;
                if let Some(picture) = self.picture {
                    if paint_after_children {
                        layers.push(picture);
                    } else {
                        layers.insert(0, picture);
                    }
                }
                layers.extend(self.foreground_picture);
                layers.extend(self.debug_foreground_picture());
                // Handle leaders remain outside the editor picture's clip.
                layers.extend(handles.into_iter().flatten());
                compositor.set_children(self.root, layers);
            }
            LayerAttachment::Clip { content, .. }
            | LayerAttachment::Transform { layer: content } => {
                compositor.set_children(content, child_layers);
            }
            LayerAttachment::OverflowClip(ref clip) => {
                if let Some(clip) = clip.active() {
                    compositor.set_children(clip, &*child_layers);
                    child_layers.clear();
                    child_layers.push(clip);
                }
                child_layers.extend(self.debug_foreground_picture());
                compositor.set_children(self.root, child_layers);
            }
            LayerAttachment::ImageFilterChain(ref layers) => {
                layers.borrow().attach(compositor, self.root, child_layers);
            }
            LayerAttachment::RasterEffects(ref layers) => {
                debug_assert!(child_layers.is_empty(), "retained image is a leaf");
                layers.attach(compositor, self.root, self.picture);
            }
            _ => {
                let layer = self
                    .attachment
                    .primary_layer()
                    .expect("non-direct attachment has a layer");
                compositor.set_children(layer, child_layers);
                compositor.set_children(self.root, [layer]);
            }
        }
    }

    /// The picture of a button's focus ring, above its content. Most buttons
    /// never have the focus, so the first ring makes it.
    pub(crate) fn ensure_focus_ring_picture(&mut self, compositor: &mut LayerTree) -> LayerId {
        if let Some(picture) = self.foreground_picture {
            return picture;
        }
        debug_assert!(matches!(self.attachment, LayerAttachment::Direct));
        let picture = compositor.create_picture(
            DisplayList::new(),
            Rect::from_origin_size(Offset::ZERO, Size::ZERO),
        );
        let debug = self.debug_foreground_picture();
        let (_, existing) = compositor.layer(self.root).expect("live button root");
        let children: LayerList = existing
            .iter()
            .copied()
            .filter(|child| Some(*child) != debug)
            .chain([picture])
            .chain(debug)
            .collect();
        compositor.set_children(self.root, children);
        self.foreground_picture = Some(picture);
        picture
    }

    #[cfg(debug_assertions)]
    pub(crate) fn update_debug_image_filter(
        &mut self,
        compositor: &mut LayerTree,
        active: bool,
    ) -> bool {
        match (self.debug_image_filter, active) {
            (None, false) | (Some(_), true) => false,
            (None, true) => {
                self.debug_image_filter = Some(
                    compositor.create_color_filter(incular_rendering::ColorFilter::invert(1.)),
                );
                true
            }
            (Some(layer), false) => {
                self.debug_image_filter = None;
                compositor.remove(layer);
                true
            }
        }
    }

    fn debug_foreground_picture(&self) -> Option<LayerId> {
        #[cfg(debug_assertions)]
        {
            self.debug_foreground.as_ref().map(|debug| debug.group)
        }
        #[cfg(not(debug_assertions))]
        {
            None
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn has_debug_foreground_picture(&self) -> bool {
        self.debug_foreground.is_some()
    }

    /// Grid glow sits outside the viewport clip and is allocated only
    /// while it actually paints. Returns whether child layers must resync.
    pub(crate) fn update_grid_edge_picture(
        &mut self,
        compositor: &mut LayerTree,
        picture: &DisplayList,
        bounds: Rect,
    ) -> bool {
        match (picture.commands().is_empty(), self.picture) {
            (true, None) => return false,
            (false, Some(id)) => {
                compositor.update_picture_if_changed(id, picture, bounds);
                return false;
            }
            (true, Some(id)) => {
                self.picture = None;
                compositor.remove(id);
            }
            (false, None) => {
                let id = compositor.create_picture(DisplayList::new(), bounds);
                compositor.update_picture_if_changed(id, picture, bounds);
                self.picture = Some(id);
            }
        }
        if let Some(grid) = self.grid_stretch() {
            self.attach_grid_stretch(compositor, &grid.borrow());
            return false;
        }
        if let LayerAttachment::Clip {
            clip,
            content,
            overflow_active,
            ..
        } = &self.attachment
        {
            let stage = if overflow_active.get().unwrap_or(true) {
                *clip
            } else {
                *content
            };
            compositor.set_children(
                self.root,
                std::iter::once(stage)
                    .chain(self.picture)
                    .chain(self.debug_foreground_picture())
                    .collect::<LayerList>(),
            );
            false
        } else {
            true
        }
    }

    /// Lazily retains a diagnostic picture above the child. Returns
    /// whether the direct child's layer attachment must be synchronized.
    #[cfg(debug_assertions)]
    pub(crate) fn update_debug_foreground_picture(
        &mut self,
        compositor: &mut LayerTree,
        picture: &DisplayList,
        bounds: Rect,
        slivers: &[crate::scrolling::DebugSliverRegion],
    ) -> bool {
        let empty = picture.commands().is_empty() && slivers.is_empty();
        match (empty, self.debug_foreground.as_mut()) {
            (true, None) => return false,
            (false, Some(debug)) => {
                debug.update(compositor, picture, bounds, slivers);
                return false;
            }
            (true, Some(_)) => {
                if let Some(debug) = self.debug_foreground.take() {
                    debug.remove(compositor);
                }
            }
            (false, None) => {
                let mut debug = Box::new(DebugForeground {
                    group: compositor.create_transform(CoreTransform::IDENTITY),
                    picture: compositor.create_picture(DisplayList::new(), bounds),
                    guides: Vec::new(),
                });
                compositor.set_children(debug.group, [debug.picture]);
                debug.update(compositor, picture, bounds, slivers);
                self.debug_foreground = Some(debug);
            }
        }
        if let Some(grid) = self.grid_stretch() {
            self.attach_grid_stretch(compositor, &grid.borrow());
            return false;
        }
        if let LayerAttachment::Clip {
            clip,
            content,
            overflow_active,
            ..
        } = &self.attachment
        {
            let stage = if overflow_active.get().unwrap_or(true) {
                *clip
            } else {
                self.single_scroll_stretch().unwrap_or(*content)
            };
            compositor.set_children(
                self.root,
                std::iter::once(stage)
                    .chain(self.picture)
                    .chain(self.scrollbar_thumb.as_ref().map(|thumb| thumb.transform))
                    .chain(self.debug_foreground_picture())
                    .collect::<LayerList>(),
            );
            false
        } else {
            true
        }
    }

    /// Removes every layer, the root first: the compositor lets go of what
    /// the whole subtree published once, not again for each layer below.
    pub(crate) fn remove(&mut self, compositor: &mut LayerTree) {
        compositor.remove(self.root);
        self.remove_owned_except_root(compositor);
    }
}

#[cfg(debug_assertions)]
#[derive(Clone, Debug)]
struct DebugForeground {
    group: LayerId,
    picture: LayerId,
    /// A solid blur and the strokes it blurs, for each visible sliver.
    guides: Vec<[LayerId; 2]>,
}

#[cfg(debug_assertions)]
impl DebugForeground {
    fn update(
        &mut self,
        compositor: &mut LayerTree,
        picture: &DisplayList,
        bounds: Rect,
        slivers: &[crate::scrolling::DebugSliverRegion],
    ) {
        compositor.update_picture_if_changed(self.picture, picture, bounds);
        let previous = self.guides.len();
        for [blur, strokes] in self.guides.drain(slivers.len().min(previous)..) {
            compositor.remove(strokes);
            compositor.remove(blur);
        }
        for (index, sliver) in slivers.iter().enumerate() {
            let mut canvas = incular_rendering::Canvas::default();
            let sigma = incular_rendering::debug_paint_sliver_guides(
                &mut canvas,
                sliver.bounds,
                sliver.axis,
                sliver.reversed,
            );
            // Flutter's solid blur: the strokes over their blurred copy.
            let solid = DropShadowEffect::asymmetric(
                Offset::ZERO,
                sigma,
                sigma,
                incular_rendering::DEBUG_SLIVER_GUIDE_COLOR,
            );
            if index == self.guides.len() {
                let blur = compositor.create_drop_shadow(solid);
                let strokes = compositor.create_picture(DisplayList::new(), sliver.bounds);
                compositor.set_children(blur, [strokes]);
                self.guides.push([blur, strokes]);
            }
            let [blur, strokes] = self.guides[index];
            compositor.update_drop_shadow(blur, solid);
            let bounds = incular_config::EdgeInsets::all(sigma)
                .inflate_rect(sliver.bounds)
                .unwrap_or(sliver.bounds);
            compositor.update_picture_if_changed(strokes, &canvas.finish(), bounds);
        }
        if self.guides.len() != previous {
            compositor.set_children(
                self.group,
                self.guides
                    .iter()
                    .map(|guide| guide[0])
                    .chain([self.picture])
                    .collect::<LayerList>(),
            );
        }
    }

    fn remove(self, compositor: &mut LayerTree) {
        for [blur, strokes] in self.guides {
            compositor.remove(strokes);
            compositor.remove(blur);
        }
        compositor.remove(self.picture);
        compositor.remove(self.group);
    }
}

fn sync_backdrop_config(
    compositor: &mut LayerTree,
    layer: LayerId,
    enabled: bool,
    config: Option<&incular_rendering::ImageFilterConfig>,
    size: Size,
) {
    use incular_rendering::ImageFilterContext;
    let filter = config.filter(|_| enabled).map(|config| {
        // The retained layer's transform transports this local box into
        // the active target; storing its offset here would count it twice.
        config.resolve(ImageFilterContext {
            bounds: Rect::from_origin_size(Offset::ZERO, size),
        })
    });
    compositor.update_backdrop_image_filter(layer, filter);
}

fn needs_picture(widget: &WidgetKind) -> bool {
    if let WidgetKind::Decorated {
        background, border, ..
    } = widget
    {
        // A hit-only decoration uses its child's paint layers.
        return background.is_some() || border.is_some();
    }
    if let WidgetKind::CustomPaint {
        painter, drawing, ..
    } = widget
    {
        return painter.is_some() || drawing.as_ref().is_some_and(|it| it.draws());
    }
    if let WidgetKind::Button(spec) = widget {
        // A button that is only a hit surface paints in none of its states.
        let pressed = spec
            .pressed_color
            .or(spec.hover_color)
            .or(spec.focused_color);
        return [
            Some(spec.color),
            spec.hover_color,
            pressed,
            spec.disabled_color,
        ]
        .into_iter()
        .flatten()
        .any(|color| color.alpha != 0);
    }
    matches!(
        widget,
        WidgetKind::Box { .. }
            | WidgetKind::Shape { .. }
            | WidgetKind::RepaintBoundary { enabled: None, .. }
            | WidgetKind::Colored { .. }
            | WidgetKind::Banner { .. }
            | WidgetKind::Text { .. }
            | WidgetKind::SelectableText { .. }
            | WidgetKind::TextField(_)
            | WidgetKind::Image { .. }
            | WidgetKind::Scroll { .. }
            | WidgetKind::SliverViewport { .. }
            | WidgetKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::RenderBox(_),
                ..
            }
    )
}

fn text_shadow_effect(shadow: incular_text::TextShadow) -> DropShadowEffect {
    let sigma = crate::utilities::banner_shadow_sigma(shadow.blur_radius);
    DropShadowEffect::asymmetric(shadow.offset, sigma, sigma, shadow.color)
}

/// Clip geometry a clip render object resolves for its laid-out size.
#[derive(Clone, Debug)]
enum ClipGeometry {
    Rect(Rect),
    RRect(RRect),
    Oval(Rect),
    RSuperellipse(RSuperellipse),
    Path(Arc<Path>),
}

impl ClipGeometry {
    fn accepts_hit(&self, point: Offset, outer_rect_only: bool) -> bool {
        let contains_rect = |rect: Rect| {
            point.x >= rect.origin.x
                && point.y >= rect.origin.y
                && point.x < rect.origin.x + rect.size.width
                && point.y < rect.origin.y + rect.size.height
        };
        if outer_rect_only {
            return match self {
                Self::Rect(rect) | Self::Oval(rect) => contains_rect(*rect),
                Self::RRect(rrect) => contains_rect(rrect.rect),
                Self::RSuperellipse(shape) => contains_rect(shape.rect),
                Self::Path(path) => path.bounds().is_some_and(contains_rect),
            };
        }
        match self {
            Self::Rect(rect) => contains_rect(*rect),
            Self::RRect(rrect) => contains_rect(rrect.rect) && rrect.contains(point),
            Self::Oval(rect) => {
                let x = (point.x - rect.origin.x - rect.size.width * 0.5) / rect.size.width;
                let y = (point.y - rect.origin.y - rect.size.height * 0.5) / rect.size.height;
                (x * x + y * y).partial_cmp(&0.25) != Some(std::cmp::Ordering::Greater)
            }
            Self::RSuperellipse(shape) => shape.contains(point),
            Self::Path(path) => path.contains(point, FillRule::NonZero),
        }
    }
}

fn rect_path(rect: Rect) -> Arc<Path> {
    let mut lines = Path::builder();
    lines
        .move_to(rect.origin)
        .line_to(Offset::new(rect.origin.x + rect.size.width, rect.origin.y))
        .line_to(Offset::new(
            rect.origin.x + rect.size.width,
            rect.origin.y + rect.size.height,
        ))
        .line_to(Offset::new(rect.origin.x, rect.origin.y + rect.size.height))
        .close();
    Arc::new(lines.build())
}

/// Resolves a clip node's geometry from its kind and laid-out size. A
/// [`crate::layout::ClipDelegate`] derives the shape from the size; without one
/// the widget's own rectangle, radii or path apply.
fn clip_geometry(kind: &RenderKind, size: Size) -> Option<ClipGeometry> {
    let bounds = Rect::from_origin_size(Offset::ZERO, size);
    Some(match kind {
        RenderKind::ClipRect { clipper, .. } => ClipGeometry::Rect(
            clipper
                .as_ref()
                .map_or(bounds, |clipper| clipper.clip(size).bounds()),
        ),
        RenderKind::ClipRRect {
            radius, clipper, ..
        } => {
            let bounds = match clipper.as_ref().map(|clipper| clipper.clip(size)) {
                None => bounds,
                Some(ClipShape::RRect(rrect)) => return Some(ClipGeometry::RRect(rrect)),
                Some(ClipShape::Oval(rect)) => return Some(ClipGeometry::Oval(rect)),
                Some(shape) => shape.bounds(),
            };
            if radius.has_elliptical_corners() {
                ClipGeometry::Path(Arc::new(radius.to_rounded_rect(bounds).to_path()))
            } else {
                ClipGeometry::RRect(RRect::new(bounds, radius.to_corner_radii()))
            }
        }
        RenderKind::ClipOval { clipper, .. } => ClipGeometry::Oval(
            clipper
                .as_ref()
                .map_or(bounds, |clipper| clipper.clip(size).bounds()),
        ),
        RenderKind::ClipPath { path, clipper, .. } => {
            match clipper.as_ref().map(|clipper| clipper.clip(size)) {
                None => ClipGeometry::Path(path.clone().unwrap_or_else(|| rect_path(bounds))),
                Some(ClipShape::Rect(rect)) => ClipGeometry::Rect(rect),
                Some(ClipShape::RRect(rrect)) => ClipGeometry::RRect(rrect),
                Some(ClipShape::Oval(rect)) => ClipGeometry::Oval(rect),
                Some(ClipShape::RSuperellipse(shape)) => ClipGeometry::RSuperellipse(shape),
                Some(ClipShape::Path(path)) => ClipGeometry::Path(path),
            }
        }
        // Viewports and other clipping kinds clip to their own bounds.
        _ => ClipGeometry::Rect(bounds),
    })
}

fn apply_clip_geometry(compositor: &mut LayerTree, clip: LayerId, geometry: &ClipGeometry) {
    match geometry {
        ClipGeometry::Rect(rect) => {
            compositor.update_clip(clip, *rect);
        }
        ClipGeometry::RRect(rrect) => {
            compositor.update_clip_rrect(clip, *rrect);
        }
        ClipGeometry::Oval(rect) => {
            compositor.update_clip_oval(clip, *rect);
        }
        ClipGeometry::RSuperellipse(shape) => {
            compositor.update_clip_rsuperellipse(clip, *shape);
        }
        ClipGeometry::Path(path) => {
            compositor.update_clip_path(clip, path.clone(), FillRule::NonZero);
        }
    }
}

fn shape_clip_coverage(mode: Clip) -> incular_rendering::ClipCoverage {
    use incular_rendering::ClipCoverage;
    match mode {
        Clip::None | Clip::HardEdge => ClipCoverage::HardEdge,
        Clip::AntiAlias => ClipCoverage::AntiAlias,
        Clip::AntiAliasWithSaveLayer => ClipCoverage::AntiAliasWithSaveLayer,
    }
}

/// One resolved shape, used by raster and hit testing.
#[derive(Clone, Debug)]
struct CachedClip {
    size: Size,
    kind: RenderKind,
    geometry: ClipGeometry,
}

/// Whether two clip kinds share the non-delegate inputs (corner radii, path)
/// that shape the clip geometry.
fn same_clip_inputs(old: &RenderKind, new: &RenderKind) -> bool {
    match (old, new) {
        (RenderKind::ClipRect { .. }, RenderKind::ClipRect { .. })
        | (RenderKind::ClipOval { .. }, RenderKind::ClipOval { .. }) => true,
        (RenderKind::ClipRRect { radius: a, .. }, RenderKind::ClipRRect { radius: b, .. }) => {
            a == b
        }
        (RenderKind::ClipPath { path: a, .. }, RenderKind::ClipPath { path: b, .. }) => a == b,
        _ => false,
    }
}

fn clip_delegate(kind: &RenderKind) -> Option<&ClipDelegate> {
    match kind {
        RenderKind::ClipRect { clipper, .. }
        | RenderKind::ClipRRect { clipper, .. }
        | RenderKind::ClipOval { clipper, .. }
        | RenderKind::ClipPath { clipper, .. } => clipper.as_ref(),
        _ => None,
    }
}

fn cached_clip<'a>(
    cache: &'a mut Option<CachedClip>,
    kind: &RenderKind,
    size: Size,
) -> Option<&'a ClipGeometry> {
    let reuse = cache.as_ref().is_some_and(|cached| {
        cached.size == size
            && (cached.kind == *kind
                || (same_clip_inputs(&cached.kind, kind)
                    && match (clip_delegate(&cached.kind), clip_delegate(kind)) {
                        (Some(old), Some(new)) => old == new || !new.reclips_from(old),
                        (None, None) => true,
                        _ => false,
                    }))
    });
    if reuse {
        let cached = cache.as_mut().expect("existing clip cache");
        if cached.kind != *kind {
            cached.kind = kind.clone();
        }
    } else {
        *cache = Some(CachedClip {
            size,
            kind: kind.clone(),
            geometry: clip_geometry(kind, size)?,
        });
    }
    cache.as_ref().map(|cached| &cached.geometry)
}

impl RenderLayers {
    pub(crate) fn accepts_clip_hit(&self, kind: &RenderKind, size: Size, local: Offset) -> bool {
        let delegate = clip_delegate(kind);
        if delegate.is_some_and(|delegate| !delegate.clips_hit_tests()) {
            return true;
        }
        // RenderClipRect and RenderClipRRect only narrow their normal box
        // with an explicit clipper. Oval always tests its ellipse; Incular's
        // explicit ClipPath shape corresponds to Flutter's path clipper.
        if !matches!(
            kind,
            RenderKind::ClipRect {
                clipper: Some(_),
                ..
            } | RenderKind::ClipRRect {
                clipper: Some(_),
                ..
            } | RenderKind::ClipOval { .. }
                | RenderKind::ClipPath {
                    clipper: Some(_),
                    ..
                }
                | RenderKind::ClipPath { path: Some(_), .. }
        ) {
            return true;
        }
        let outer_rect_only = delegate.is_some_and(ClipDelegate::clips_hit_tests_to_outer_rect);
        self.clip_geometry.as_ref().is_none_or(|cache| {
            cached_clip(&mut cache.borrow_mut(), kind, size)
                .is_none_or(|geometry| geometry.accepts_hit(local, outer_rect_only))
        })
    }

    pub(crate) fn has_layout_overflow(&self) -> bool {
        self.layout_overflow.get()
    }

    pub(crate) fn set_layout_overflow(&self, overflow: bool) {
        self.layout_overflow.set(overflow);
    }

    fn box_paint_clip<'a>(&self, kind: &'a RenderKind) -> Option<BoxPaintClip<'a>> {
        match kind {
            RenderKind::ClipRect {
                clip_behavior,
                clipper,
            }
            | RenderKind::ClipRRect {
                clip_behavior,
                clipper,
                ..
            }
            | RenderKind::ClipOval {
                clip_behavior,
                clipper,
            }
            | RenderKind::ClipPath {
                clip_behavior,
                clipper,
                ..
            } if *clip_behavior != Clip::None => Some(
                clipper
                    .as_ref()
                    .map_or(BoxPaintClip::LayoutBounds, BoxPaintClip::Custom),
            ),
            RenderKind::TwoDimensionalScrollView { config }
            | RenderKind::TwoDimensionalViewport { config }
                if config.clip_behavior() != Clip::None && self.layout_overflow.get() =>
            {
                Some(BoxPaintClip::LayoutBounds)
            }
            RenderKind::Stack { stack }
                if stack.clip_behavior != Clip::None && self.layout_overflow.get() =>
            {
                Some(BoxPaintClip::LayoutBounds)
            }
            RenderKind::Flex { clip_behavior, .. }
            | RenderKind::IndexedStack { clip_behavior, .. }
                if *clip_behavior != Clip::None && self.layout_overflow.get() =>
            {
                Some(BoxPaintClip::LayoutBounds)
            }
            _ => None,
        }
    }

    #[must_use]
    pub(crate) fn has_box_semantic_clip(&self, kind: &RenderKind) -> bool {
        self.box_paint_clip(kind).is_some()
    }

    /// The clip bounds for accessibility are independent of the paint
    /// and hit-test shape, as in Flutter's describeApproximatePaintClip.
    pub(crate) fn approximate_box_paint_clip(&self, kind: &RenderKind, size: Size) -> Option<Rect> {
        Some(match self.box_paint_clip(kind)? {
            BoxPaintClip::LayoutBounds => Rect::from_origin_size(Offset::ZERO, size),
            BoxPaintClip::Custom(clipper) => clipper.approximate_clip_rect(size),
        })
    }

    /// Keep the child's content and clip stage available, but bypass the
    /// stage when the layout reports no visual overflow.
    pub(crate) fn apply_overflow_rect_clip(
        &self,
        compositor: &mut LayerTree,
        size: Size,
        enabled: bool,
    ) {
        let LayerAttachment::Clip {
            clip,
            content,
            overflow_active,
            ..
        } = &self.attachment
        else {
            return;
        };
        if let Some(grid) = self.grid_stretch() {
            if overflow_active.get() != Some(enabled) {
                let (parent, child) = if enabled {
                    (*clip, *content)
                } else {
                    (self.root, *content)
                };
                if enabled {
                    attach_without_displacing(compositor, self.root, *clip);
                    compositor.set_children(parent, [child]);
                } else {
                    attach_without_displacing(compositor, parent, child);
                }
                overflow_active.set(Some(enabled));
                self.attach_grid_stretch(compositor, &grid.borrow());
            }
            if enabled {
                compositor.update_clip(*clip, Rect::from_origin_size(Offset::ZERO, size));
            }
            return;
        }
        if overflow_active.get() != Some(enabled) {
            let content = self.single_scroll_stretch().unwrap_or(*content);
            if enabled {
                compositor.set_children(*clip, [content]);
            } else {
                compositor.set_children(*clip, []);
            }
            let stage = if enabled { *clip } else { content };
            compositor.set_children(
                self.root,
                std::iter::once(stage)
                    .chain(self.picture)
                    .chain(self.scrollbar_thumb.as_ref().map(|thumb| thumb.transform))
                    .chain(self.debug_foreground_picture())
                    .collect::<LayerList>(),
            );
            overflow_active.set(Some(enabled));
        }
        if enabled {
            compositor.update_clip(*clip, Rect::from_origin_size(Offset::ZERO, size));
        }
    }

    pub(crate) fn apply_overflow_clip_with_coverage(
        &self,
        compositor: &mut LayerTree,
        size: Size,
        behavior: Clip,
        overflows: bool,
    ) {
        if let LayerAttachment::OverflowClip(clip) = &self.attachment {
            let rect = Rect::from_origin_size(Offset::ZERO, size);
            self.clip_overflow(compositor, clip, overflows.then_some((rect, behavior)));
            return;
        }
        if let LayerAttachment::Clip { clip, .. } = &self.attachment {
            compositor.update_clip_rect_coverage(*clip, shape_clip_coverage(behavior));
            self.apply_overflow_rect_clip(compositor, size, overflows);
        }
    }

    /// Clips the children to `bounds`, or not at all.
    fn clip_overflow(
        &self,
        compositor: &mut LayerTree,
        clip: &OverflowClip,
        bounds: Option<(Rect, Clip)>,
    ) {
        let was_active = clip.active.replace(bounds.is_some());
        let Some((rect, behavior)) = bounds else {
            if was_active && let Some(layer) = clip.layer.get() {
                let (_, children) = compositor.layer(layer).expect("live overflow clip");
                let children: LayerList = children
                    .iter()
                    .copied()
                    .chain(self.debug_foreground_picture())
                    .collect();
                // Taken over from the clip in one step: linked layers must
                // not see them leave the scene.
                compositor.set_children(self.root, children);
            }
            return;
        };
        let coverage = shape_clip_coverage(behavior);
        let layer = if let Some(layer) = clip.layer.get() {
            compositor.update_clip_rect_coverage(layer, coverage);
            compositor.update_clip(layer, rect);
            layer
        } else {
            let layer = compositor.create_clip_rect_with_coverage(rect, coverage);
            clip.layer.set(Some(layer));
            layer
        };
        if !was_active {
            let debug = self.debug_foreground_picture();
            let (_, existing) = compositor.layer(self.root).expect("live overflow root");
            let mut children: LayerList = existing
                .iter()
                .copied()
                .filter(|child| Some(*child) != debug)
                .collect();
            // The clip enters the scene before it takes the children over.
            children.push(layer);
            compositor.set_children(self.root, &children);
            children.pop();
            compositor.set_children(layer, children);
            compositor.set_children(
                self.root,
                std::iter::once(layer).chain(debug).collect::<LayerList>(),
            );
        }
    }

    /// Rebuilds the clip geometry from the kind and size. The compositor keeps
    /// its geometry when the size and clip inputs (radius, path) are unchanged
    /// and the current delegate does not reclip against the one that produced it
    /// (`CustomClipper::should_reclip`), as Flutter's `_RenderCustomClip` does.
    fn apply_clip(&self, compositor: &mut LayerTree, kind: &RenderKind, size: Size) {
        if let RenderKind::CustomLayout { delegate } = kind
            && let Some(behavior) = delegate.overflow_clip()
        {
            let always_clip = matches!(
                delegate,
                crate::custom_layout::CustomLayoutDelegate::Flow(_)
            );
            self.apply_overflow_clip_with_coverage(
                compositor,
                size,
                behavior,
                always_clip || self.layout_overflow.get(),
            );
            return;
        }
        if let RenderKind::Flex { clip_behavior, .. }
        | RenderKind::Wrap { clip_behavior, .. }
        | RenderKind::Unconstrained { clip_behavior, .. } = *kind
        {
            self.apply_overflow_clip_with_coverage(
                compositor,
                size,
                clip_behavior,
                self.layout_overflow.get(),
            );
            return;
        }
        if let RenderKind::SliverViewport { config } = kind {
            self.apply_overflow_clip_with_coverage(
                compositor,
                size,
                config.clip_behavior,
                self.layout_overflow.get(),
            );
            return;
        }
        let stack_clip = match kind {
            RenderKind::Stack { stack } => Some(stack.clip_behavior),
            RenderKind::IndexedStack { clip_behavior, .. } => Some(*clip_behavior),
            _ => None,
        };
        if let Some(behavior) = stack_clip {
            self.apply_overflow_clip_with_coverage(
                compositor,
                size,
                behavior,
                self.layout_overflow.get(),
            );
            return;
        }
        if matches!(
            kind,
            RenderKind::Scroll { .. } | RenderKind::FittedBox { .. }
        ) {
            // The viewport supplies its laid-out child's translated bounds.
            return;
        }
        let LayerAttachment::Clip { clip, .. } = &self.attachment else {
            return;
        };
        if let RenderKind::ClipRRect { clip_behavior, .. }
        | RenderKind::ClipPath { clip_behavior, .. } = kind
        {
            if let Some(cache) = &self.clip_geometry
                && let Some(geometry) = cached_clip(&mut cache.borrow_mut(), kind, size)
            {
                let geometry = match geometry {
                    ClipGeometry::Rect(rect) => LayerClipGeometry::Rect(*rect),
                    ClipGeometry::RRect(rrect) => LayerClipGeometry::RRect(*rrect),
                    ClipGeometry::Oval(rect) => LayerClipGeometry::Oval(*rect),
                    ClipGeometry::RSuperellipse(shape) => LayerClipGeometry::RSuperellipse(*shape),
                    ClipGeometry::Path(path) => LayerClipGeometry::Path(path.clone()),
                };
                compositor.update_clip_geometry(
                    *clip,
                    geometry,
                    shape_clip_coverage(*clip_behavior),
                );
            }
            return;
        }
        // A coverage change does not recalculate cached clipper geometry.
        match kind {
            RenderKind::ClipRect { clip_behavior, .. } => {
                compositor.update_clip_rect_coverage(*clip, shape_clip_coverage(*clip_behavior));
            }
            RenderKind::ClipOval { clip_behavior, .. } => {
                compositor.update_clip_oval_coverage(*clip, shape_clip_coverage(*clip_behavior));
            }
            _ => {}
        }
        if let Some(cache) = &self.clip_geometry
            && let Some(geometry) = cached_clip(&mut cache.borrow_mut(), kind, size)
        {
            apply_clip_geometry(compositor, *clip, geometry);
        }
    }
}
