//! Flutter's `_BoxDecorationPainter` (`painting/box_decoration.dart`),
//! `Border.paint` (`painting/box_border.dart`) and `DecorationPosition`:
//! every part of a [`BoxDecoration`] painted at the decorated box's size,
//! behind or in front of the child.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use incular_config::{Clip, EdgeInsets, EdgeInsetsGeometry, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{
    BlendMode, Brush, Canvas, CornerRadii, DisplayList, FillRule, Path, RRect,
};

use super::decoration::{
    Border, BorderDirectional, BorderSide, BorderStyle, BoxDecoration, BoxShadow, BoxShape,
    DecorationImage, DecorationImageSource, faded_decoration_image,
};
use super::geometry::{BorderRadius, Radius};
use crate::layout::ClipDelegate;
use crate::{
    ClipPath, ClipShape, CustomClipper, CustomPaint, IgnorePointer, Image, LayoutBuilder,
    Positioned, Stack, StackFit, Widget,
};

/// Flutter `DecorationPosition`: whether a decoration paints behind or in
/// front of the child.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DecorationPosition {
    #[default]
    Background,
    Foreground,
}

/// Host debug switch for box-decoration masks. The underlying painted
/// shape, offset, spread and color remain unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DebugDisableBoxShadowBlur(pub(crate) bool);

impl BoxDecoration {
    /// Whether painting this decoration needs more than a fill and one
    /// uniform positive-width inside border: shadows, a circle, an
    /// image, or a border needing paths to preserve its stroke semantics.
    #[must_use]
    pub(crate) fn needs_full_painter(&self) -> bool {
        !self.box_shadow.is_empty()
            || self.background_blend_mode.is_some()
            || self.has_aligned_gradient()
            || self.directional_border.is_some()
            || self.custom_border.is_some()
            || self.shape == BoxShape::Circle
            || self.image.is_some()
            || self.has_elliptical_corners()
            || self.border.is_some_and(|border| {
                !border.is_uniform()
                        || border.top.stroke_align != -1.0
                        // A solid width-zero side is a physical-pixel
                        // hairline, not a fill or an omitted outline. The
                        // analytic inside-border command cannot encode it.
                        || border.top.style == BorderStyle::Solid && border.top.width == 0.
            })
    }

    /// Returns the space reserved by the border inside this decoration.
    ///
    /// A logical border keeps its start and end edges until the caller
    /// resolves the returned geometry. No border returns `None`.
    #[must_use]
    pub fn padding(&self) -> Option<EdgeInsetsGeometry> {
        if let Some(border) = &self.custom_border {
            return Some(border.dimensions(None).into());
        }
        if let Some(border) = self.directional_border.as_deref() {
            return Some(border.dimensions().into());
        }
        self.border.map(|border| border.stroke_insets().into())
    }

    /// `_BoxDecorationPainter._paintShadows` for one shadow: its box,
    /// shifted and inflated, filled with its color before the blur.
    #[must_use]
    pub fn paint_shadow(&self, size: Size, shadow: &BoxShadow) -> DisplayList {
        let bounds = shadow.paint_bounds(Rect::from_origin_size(Offset::ZERO, size));
        let mut canvas = Canvas::default();
        if bounds.size.width > 0.0 && bounds.size.height > 0.0 {
            self.fill_box(&mut canvas, bounds, Brush::Solid(shadow.color));
        }
        canvas.finish()
    }

    /// `_BoxDecorationPainter._paintBackgroundColor`: the color or
    /// gradient over the box, pulled in by half of each opaque solid side's
    /// stroke inset. `None` without a color or gradient.
    #[must_use]
    pub fn paint_background(&self, size: Size) -> Option<DisplayList> {
        self.paint_background_for_direction(size, TextDirection::Ltr)
    }

    /// Paints against the specified logical direction without a retained shader cache.
    #[must_use]
    pub fn paint_background_for_direction(
        &self,
        size: Size,
        direction: TextDirection,
    ) -> Option<DisplayList> {
        let rect = Rect::from_origin_size(Offset::ZERO, size);
        let aligned = self.resolve_aligned_gradient(rect, direction);
        if self.directional_border_radius.is_some() || self.directional_border.is_some() {
            return self
                .clone()
                .resolved_for_direction(direction)
                .paint_background_with_gradient(rect, aligned);
        }
        self.paint_background_with_gradient(rect, aligned)
    }

    fn paint_background_with_gradient(
        &self,
        rect: Rect,
        aligned: Option<Brush>,
    ) -> Option<DisplayList> {
        let brush = aligned
            .or_else(|| self.gradient.clone())
            .or_else(|| self.color.map(Brush::Solid))?;
        let adjusted = match self.border.filter(|_| self.custom_border.is_none()) {
            Some(border) => {
                let adjusted_side = |side: BorderSide| {
                    if side.color.alpha == 255 && side.style == BorderStyle::Solid {
                        side.stroke_inset() / 2.0
                    } else {
                        0.0
                    }
                };
                deflate_sides(
                    rect,
                    EdgeInsets::only(
                        adjusted_side(border.left),
                        adjusted_side(border.top),
                        adjusted_side(border.right),
                        adjusted_side(border.bottom),
                    ),
                )
            }
            None => rect,
        };
        let mut canvas = Canvas::default();
        self.fill_box(&mut canvas, adjusted, brush);
        Some(canvas.finish())
    }

    /// Flutter `Border.paint` for this decoration's shape and radius.
    /// `None` without a border.
    ///
    /// In debug builds, rejects border combinations that the plain
    /// rectangular fallback cannot represent.
    #[must_use]
    pub fn paint_border(&self, size: Size) -> Option<DisplayList> {
        self.paint_border_for_direction(size, Some(TextDirection::Ltr))
    }

    /// Paints the original logical or physical stroke against this direction.
    #[must_use]
    pub fn paint_border_for_direction(
        &self,
        size: Size,
        direction: Option<TextDirection>,
    ) -> Option<DisplayList> {
        let rect = Rect::from_origin_size(Offset::ZERO, size);
        let radius = self.effective_radius(direction.unwrap_or(TextDirection::Ltr));
        let mut canvas = Canvas::default();
        let painted = if let Some(border) = &self.custom_border {
            border.paint(&mut canvas, rect, direction, self.shape, radius)
        } else if let Some(border) = self.directional_border.as_deref() {
            border.paint(&mut canvas, rect, direction, self.shape, radius)
        } else {
            self.border?.paint(&mut canvas, rect, self.shape, radius)
        };
        painted.then(|| canvas.finish())
    }

    /// `_BoxDecorationPainter._paintBox`'s geometry: a circle inscribed in
    /// the shortest side, or the rectangle with its corner radii.
    /// Fills the decoration's shape over `rect`. Circles and rectangles with
    /// circular corners paint as rounded rectangles, which renderers draw
    /// analytically as Skia's `drawCircle` / `drawRRect` do; elliptical
    /// corners fall back to a path.
    fn fill_box(&self, canvas: &mut Canvas, rect: Rect, brush: Brush) {
        match self.rounded_box(rect) {
            Some(rrect) => canvas.rrect(rrect, brush),
            None => canvas.fill_path(Arc::new(self.clip_path(rect)), brush, FillRule::NonZero),
        }
    }

    fn has_elliptical_corners(&self) -> bool {
        let elliptical = |direction| {
            self.effective_radius(direction)
                .is_some_and(BorderRadius::has_elliptical_corners)
        };
        self.shape == BoxShape::Rectangle
            && (elliptical(TextDirection::Ltr)
                || self.directional_border_radius.is_some() && elliptical(TextDirection::Rtl))
    }

    /// Clip the child, not the container's foreground, background, or shadow.
    pub(crate) fn clip_child(&self, mode: Clip, child: Widget) -> Widget {
        // Keep the framework's observable ClipPath widget. The delegate
        // still gives the renderer direct rectangle or rounded geometry
        // when it can avoid building and tessellating a path.
        ClipPath::builder()
            .clip_behavior(mode)
            .child(child)
            .build()
            .custom_clipper(BoxDecorationClipper(BoxDecoration {
                shape: self.shape,
                border_radius: self.border_radius,
                directional_border_radius: self.directional_border_radius.clone(),
                ..BoxDecoration::default()
            }))
            .into()
    }

    fn rounded_box(&self, rect: Rect) -> Option<RRect> {
        match self.shape {
            BoxShape::Circle => {
                let side = shortest_side(rect);
                let centre = center(rect);
                Some(RRect {
                    rect: Rect::from_origin_size(
                        Offset::new(centre.x - side / 2.0, centre.y - side / 2.0),
                        Size::new(side, side),
                    ),
                    radii: CornerRadii::uniform(side / 2.0),
                })
            }
            BoxShape::Rectangle => {
                let radius = self
                    .effective_radius(TextDirection::Ltr)
                    .unwrap_or_default();
                let corners = [
                    radius.top_left,
                    radius.top_right,
                    radius.bottom_right,
                    radius.bottom_left,
                ];
                if corners.iter().any(|corner| corner.x != corner.y) {
                    return None;
                }
                let [tl, tr, br, bl] = corners.map(|corner| corner.x.max(0.0));
                // SkRRect::scaleRadii: shrink every radius by one factor
                // until adjacent corners fit along each side.
                let fit = |extent: f32, sum: f32| if sum > extent { extent / sum } else { 1.0 };
                let scale = fit(rect.size.width, tl + tr)
                    .min(fit(rect.size.width, bl + br))
                    .min(fit(rect.size.height, tl + bl))
                    .min(fit(rect.size.height, tr + br));
                Some(RRect {
                    rect,
                    radii: CornerRadii {
                        top_left: tl * scale,
                        top_right: tr * scale,
                        bottom_right: br * scale,
                        bottom_left: bl * scale,
                    },
                })
            }
        }
    }

    /// Returns the outline of the decoration in `rect`. The border and
    /// shadows do not change the clip; a circle uses the shortest side.
    #[must_use]
    pub fn clip_path(&self, rect: Rect) -> Path {
        self.clip_path_for_direction(rect, TextDirection::Ltr)
    }

    /// Returns the outline after resolving the logical corners.
    #[must_use]
    pub fn clip_path_for_direction(&self, rect: Rect, direction: TextDirection) -> Path {
        match self.shape {
            BoxShape::Circle => circle_path(center(rect), shortest_side(rect) / 2.0),
            BoxShape::Rectangle => match self.effective_radius(direction) {
                Some(radius) if radius != BorderRadius::default() => rrect_path(rect, radius),
                _ => rect_path(rect),
            },
        }
    }

    /// Tests the decoration's shape at a position local to the box. This
    /// tests geometry only, regardless of color, borders, or shadows.
    #[must_use]
    pub fn hit_test(&self, size: Size, position: Offset) -> bool {
        self.hit_test_for_direction(size, position, TextDirection::Ltr)
    }

    /// Tests the geometry after resolving the logical corners.
    #[must_use]
    pub fn hit_test_for_direction(
        &self,
        size: Size,
        position: Offset,
        direction: TextDirection,
    ) -> bool {
        let bounds = Rect::from_origin_size(Offset::ZERO, size);
        let (x, y) = (position.x, position.y);
        if !((0.0..size.width).contains(&x) && (0.0..size.height).contains(&y)) {
            return false;
        }
        match self.shape {
            BoxShape::Circle => {
                let delta = position - center(bounds);
                let radius = shortest_side(bounds) / 2.0;
                delta.x.mul_add(delta.x, delta.y * delta.y) <= radius * radius
            }
            BoxShape::Rectangle => self.effective_radius(direction).is_none_or(|radius| {
                let [tl, tr, br, bl] = normalized_radii(size, clockwise_radii(radius));
                // Flutter evaluates the corner in double precision.
                // Rounding the normalized axes to f32 first can turn a
                // represented outside point into an apparent hit at 1.0.
                let (x, y) = (f64::from(x), f64::from(y));
                let (right, bottom) = (f64::from(size.width) - x, f64::from(size.height) - y);
                [
                    (x, y, tl),
                    (right, y, tr),
                    (right, bottom, br),
                    (x, bottom, bl),
                ]
                .into_iter()
                .map(|(x, y, (rx, ry))| (x, y, f64::from(rx), f64::from(ry)))
                .find(|&(x, y, rx, ry)| x < rx && y < ry)
                .is_none_or(|(x, y, rx, ry)| {
                    let dx = (rx - x) / rx;
                    let dy = (ry - y) / ry;
                    dx * dx + dy * dy <= 1.0
                })
            }),
        }
    }

    /// `_paintBackgroundImage`'s clip: the circle, or the rounded rectangle
    /// when there is a radius.
    fn image_clip(&self, rect: Rect) -> Option<Path> {
        match self.shape {
            BoxShape::Circle => Some(self.clip_path(rect)),
            BoxShape::Rectangle => self.border_radius.map(|_| self.clip_path(rect)),
        }
    }
}

struct BoxDecorationClipper(BoxDecoration);

/// The retained ClipPath resolves a Container's logical corners in the
/// same scope as its painter, not in a builder around the authored child.
pub(crate) fn resolve_box_decoration_clip(
    clipper: &ClipDelegate,
    direction: impl FnOnce() -> TextDirection,
) -> ClipDelegate {
    if let Some(box_clipper) = clipper.downcast_ref::<BoxDecorationClipper>()
        && box_clipper.0.directional_border_radius.is_some()
    {
        return ClipDelegate::new(BoxDecorationClipper(
            box_clipper.0.clone().resolved_for_direction(direction()),
        ));
    }
    clipper.tracked()
}

impl CustomClipper for BoxDecorationClipper {
    fn get_clip(&self, size: Size) -> ClipShape {
        let rect = Rect::from_origin_size(Offset::ZERO, size);
        self.0.rounded_box(rect).map_or_else(
            || ClipShape::Path(Arc::new(self.0.clip_path(rect))),
            |rounded| {
                if rounded.radii.is_zero() {
                    ClipShape::Rect(rounded.rect)
                } else {
                    ClipShape::RRect(rounded)
                }
            },
        )
    }

    fn should_reclip(&self, old: &Self) -> bool {
        self.0.shape != old.0.shape || self.0.border_radius != old.0.border_radius
    }
}

/// The image stage of a decoration: the image fitted with the resolved fit,
/// alignment, repeat, scale, sampling and opacity. The caller clips it.
pub(crate) fn decoration_image_widget(image: &DecorationImage) -> Widget {
    weighted_decoration_image(image, 1., BlendMode::SrcOver)
}

fn weighted_decoration_image(image: &DecorationImage, weight: f32, mode: BlendMode) -> Widget {
    if let Some(blend) = &image.blend {
        let weight = weight * blend.opacity;
        let from = weighted_decoration_image(&blend.from, weight * (1. - blend.t), mode);
        let to = weighted_decoration_image(&blend.to, weight * blend.t, BlendMode::Plus);
        let images =
            Stack::new([Positioned::fill(from), Positioned::fill(to)]).clip_behavior(Clip::None);
        // Flutter passes the incoming mode to the first painter inside a
        // saveLayer. Restoring an already-blended endpoint is source-over
        // even if its parent asked the endpoint to add to the destination.
        return Widget::blend(BlendMode::SrcOver, images.into());
    }
    let painted = if weight == 1. {
        leaf_decoration_image(image)
    } else {
        faded_decoration_image(Some(image), weight)
            .as_ref()
            .map_or_else(|| crate::SizedBox::shrink().into(), leaf_decoration_image)
    };
    if mode == BlendMode::SrcOver {
        painted
    } else {
        Widget::blend(mode, painted)
    }
}

fn leaf_decoration_image(image: &DecorationImage) -> Widget {
    use crate::{AlignmentGeometry, Builder, tree::DirectionRequirement};

    let has_logical_alignment = matches!(
        image.alignment_geometry,
        Some(AlignmentGeometry::Directional(_) | AlignmentGeometry::Mixed { .. })
    );
    if !has_logical_alignment && !image.match_text_direction {
        return resolved_decoration_image(image, None);
    }
    let image = image.clone();
    if cfg!(debug_assertions) && image.match_text_direction {
        return crate::LayoutBuilder::new(move |context, constraints| {
            let direction = context.text_direction();
            if direction.is_none() {
                let size = constraints.biggest();
                let configuration = crate::provider_image::local_image_configuration(
                    context,
                    (size.width.is_finite() && size.height.is_finite()).then_some(size),
                );
                if let Err(error) = image.validate_paint_configuration(&configuration) {
                    return Widget::layout_diagnostic_failure(error);
                }
            }
            resolved_decoration_image(&image, direction)
        })
        .into();
    }
    let builder =
        Builder::new(move |context| resolved_decoration_image(&image, context.text_direction()));
    if has_logical_alignment {
        builder
            .require_directionality(&DirectionRequirement {
                widget: "DecorationImage",
                reason: "No TextDirection found. Directional DecorationImage settings need a Directionality ancestor",
            })
            .into()
    } else {
        builder.into()
    }
}

fn resolved_decoration_image(image: &DecorationImage, direction: Option<TextDirection>) -> Widget {
    match &image.image {
        DecorationImageSource::Decoded(bitmap) => {
            paint_decoration_bitmap(image, bitmap.clone(), direction, 1.)
        }
        DecorationImageSource::Provider(provider) => {
            let (provider, image) = (provider.clone(), Rc::new(image.clone()));
            Widget::mount_scoped_layout_builder(
                |_| DecorationProviderState::default(),
                move |state, context, constraints| {
                    let size = constraints.biggest();
                    let configuration = crate::provider_image::local_image_configuration(
                        context,
                        (size.width.is_finite() && size.height.is_finite()).then_some(size),
                    );
                    let retained = state.last_image_for(&image);
                    let fallback_stream = match &image.placeholder {
                        Some(DecorationImageSource::Provider(fallback))
                            if retained.is_none()
                                && !state.primary_is_ready(&provider, &configuration) =>
                        {
                            Some(DecorationProviderState::stream(
                                &state.placeholder,
                                fallback,
                                configuration.clone(),
                                image.on_error.as_ref(),
                            ))
                        }
                        _ => None,
                    };
                    let primary =
                        state.primary_stream(&provider, configuration, image.on_error.as_ref());
                    let ready = match primary.frame_state() {
                        incular_image::ImageLoadState::Ready(bitmap) => {
                            state.remember_image(&image, &bitmap);
                            Some(bitmap)
                        }
                        _ => retained,
                    };
                    if let Some(bitmap) = ready {
                        state.placeholder.borrow_mut().take();
                        let source_scale = bitmap.scale() as f32;
                        return paint_decoration_bitmap(&image, bitmap, direction, source_scale);
                    }
                    match (&image.placeholder, fallback_stream) {
                        (Some(DecorationImageSource::Decoded(bitmap)), _) => {
                            paint_decoration_bitmap(&image, bitmap.clone(), direction, 1.)
                        }
                        (_, Some(stream)) => {
                            state.watch_primary(&primary);
                            if let incular_image::ImageLoadState::Ready(bitmap) =
                                stream.frame_state()
                            {
                                let source_scale = bitmap.scale() as f32;
                                paint_decoration_bitmap(&image, bitmap, direction, source_scale)
                            } else {
                                crate::SizedBox::shrink().into()
                            }
                        }
                        _ => {
                            state.placeholder.borrow_mut().take();
                            crate::SizedBox::shrink().into()
                        }
                    }
                },
                true,
            )
        }
    }
}

#[derive(Default)]
struct DecorationProviderState {
    current: RefCell<Option<ResolvedDecorationImage>>,
    last_ready: RefCell<Option<(Rc<DecorationImage>, incular_image::ImageHandle)>>,
    placeholder: RefCell<Option<ResolvedDecorationImage>>,
    primary_completion: RefCell<Option<incular_image::ImageFrameSubscription>>,
}

struct ResolvedDecorationImage {
    provider: crate::AnyImageProvider,
    configuration: incular_image::ImageConfiguration,
    stream: incular_image::ImageStream,
    error: Option<DecorationErrorBinding>,
}

struct DecorationErrorBinding {
    handler: super::decoration::DecorationImageErrorHandler,
    _lifetime: Rc<()>,
    _subscription: incular_image::ImageFrameSubscription,
}

impl ResolvedDecorationImage {
    fn sync_error(&mut self, handler: Option<&super::decoration::DecorationImageErrorHandler>) {
        if self.error.as_ref().map(|link| &link.handler) == handler {
            return;
        }
        self.error = None;
        let Some(handler) = handler.cloned() else {
            return;
        };
        let lifetime = Rc::new(());
        let active = Rc::downgrade(&lifetime);
        let callback = handler.clone();
        let subscription = self.stream.listen_frame(move |result, synchronous| {
            let Err(error) = result else {
                return;
            };
            if synchronous {
                // Never call user code while materializing the painter.
                // The token also suppresses a replay on a replaced painter.
                incular_animation::scheduler::add_post_frame_callback(move |_| {
                    if active.upgrade().is_some() {
                        callback.notify(error);
                    }
                });
            } else if active.upgrade().is_some() {
                callback.notify(error);
            }
        });
        self.error = Some(DecorationErrorBinding {
            handler,
            _lifetime: lifetime,
            _subscription: subscription,
        });
    }
}

impl crate::tree::RetainedState for DecorationProviderState {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        self.primary_completion.borrow_mut().take();
        self.last_ready.borrow_mut().take();
        self.current.borrow_mut().take();
        self.placeholder.borrow_mut().take();
    }

    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

impl DecorationProviderState {
    // A provider can change its stream key when the paint size changes.
    // Preserve its old frame for the same decoration until the new one is
    // available, but never carry pixels into a different image description.
    fn last_image_for(&self, image: &Rc<DecorationImage>) -> Option<incular_image::ImageHandle> {
        let mut last = self.last_ready.borrow_mut();
        if last
            .as_ref()
            .is_some_and(|(owner, _)| !Rc::ptr_eq(owner, image) && owner.as_ref() != image.as_ref())
        {
            last.take();
        }
        last.as_ref().map(|(_, bitmap)| bitmap.clone())
    }

    fn remember_image(&self, image: &Rc<DecorationImage>, bitmap: &incular_image::ImageHandle) {
        let mut last = self.last_ready.borrow_mut();
        if last.as_ref().is_none_or(|(owner, previous)| {
            !Rc::ptr_eq(owner, image) || previous.id() != bitmap.id()
        }) {
            last.replace((image.clone(), bitmap.clone()));
        }
    }

    fn current_stream(
        slot: &RefCell<Option<ResolvedDecorationImage>>,
        provider: &crate::AnyImageProvider,
        configuration: &incular_image::ImageConfiguration,
    ) -> Option<incular_image::ImageStream> {
        slot.borrow()
            .as_ref()
            .filter(|active| active.provider == *provider && active.configuration == *configuration)
            .map(|active| active.stream.clone())
    }

    fn primary_is_ready(
        &self,
        provider: &crate::AnyImageProvider,
        configuration: &incular_image::ImageConfiguration,
    ) -> bool {
        Self::current_stream(&self.current, provider, configuration).is_some_and(|stream| {
            matches!(
                stream.frame_state(),
                incular_image::ImageLoadState::Ready(_)
            )
        })
    }

    fn primary_stream(
        &self,
        provider: &crate::AnyImageProvider,
        configuration: incular_image::ImageConfiguration,
        on_error: Option<&super::decoration::DecorationImageErrorHandler>,
    ) -> incular_image::ImageStream {
        if Self::current_stream(&self.current, provider, &configuration).is_none() {
            self.primary_completion.borrow_mut().take();
        }
        Self::stream(&self.current, provider, configuration, on_error)
    }

    fn stream(
        slot: &RefCell<Option<ResolvedDecorationImage>>,
        provider: &crate::AnyImageProvider,
        configuration: incular_image::ImageConfiguration,
        on_error: Option<&super::decoration::DecorationImageErrorHandler>,
    ) -> incular_image::ImageStream {
        if let Some(active) = slot.borrow_mut().as_mut()
            && active.provider == *provider
            && active.configuration == configuration
        {
            active.sync_error(on_error);
            return active.stream.clone();
        }
        let stream = provider.resolve(&configuration);
        let mut active = ResolvedDecorationImage {
            provider: provider.clone(),
            configuration,
            stream: stream.clone(),
            error: None,
        };
        active.sync_error(on_error);
        slot.replace(Some(active));
        stream
    }

    fn watch_primary(self: &Rc<Self>, primary: &incular_image::ImageStream) {
        if self.primary_completion.borrow().is_some() {
            return;
        }
        let state = Rc::downgrade(self);
        let subscription = primary.listen_frame(move |result, _| {
            if result.is_ok()
                && let Some(state) = state.upgrade()
            {
                state.placeholder.borrow_mut().take();
            }
        });
        self.primary_completion.replace(Some(subscription));
    }
}

fn paint_decoration_bitmap(
    image: &DecorationImage,
    bitmap: incular_image::ImageHandle,
    direction: Option<TextDirection>,
    source_scale: f32,
) -> Widget {
    let scale = image.scale * source_scale;
    let alignment = image
        .alignment_geometry
        .map_or(image.alignment, |alignment| {
            alignment.resolve(direction.unwrap_or(TextDirection::Ltr))
        });
    let flip = image.match_text_direction && direction == Some(TextDirection::Rtl);
    // Paint.invertColors subtracts straight RGB from alpha, and puts
    // alpha + RGB into the output alpha. This is not an ordinary RGB invert.
    let filter = if image.invert_colors {
        Some(
            image
                .color_filter
                .unwrap_or_else(incular_rendering::ColorFilter::identity)
                .then(incular_rendering::ColorFilter::matrix([
                    -1., 0., 0., 1., 0., 0., -1., 0., 1., 0., 0., 0., -1., 1., 0., 1., 1., 1., 1.,
                    0.,
                ])),
        )
    } else {
        image.color_filter
    }
    .filter(|filter| !filter.is_identity());
    // Flutter's image-paint opacity modulates the source before filtering.
    // A source-replacing filter can replace even a zero incoming alpha.
    // Do not put an opacity layer around the filtered result.
    let opacity = if image.opacity.is_nan() {
        1.
    } else {
        image.opacity.clamp(0., 1.)
    };
    let painted: Widget = if image.center_slice.is_some() || flip {
        painted_image(ImagePaint {
            image: bitmap,
            scale,
            fit: image.fit,
            alignment,
            center_slice: image.center_slice,
            repeat: image.repeat,
            flip_horizontally: flip,
            sampling: image.filter_quality.sampling(),
            is_anti_alias: image.is_anti_alias,
            opacity,
        })
    } else {
        Image::new(bitmap)
            .fit(image.resolved_fit())
            .alignment(alignment)
            .repeat(image.repeat)
            .scale(scale)
            .filter_quality(image.filter_quality)
            .is_anti_alias(image.is_anti_alias)
            .paint_opacity(opacity)
            .into()
    };
    if let Some(filter) = filter {
        Widget::source_color_filter(filter, painted)
    } else {
        painted
    }
}

#[derive(Default)]
struct DecorationGradientCache(RefCell<Option<CachedGradient>>);

struct CachedGradient {
    source: Rc<BoxDecoration>,
    rect: Rect,
    gradient: Brush,
}

impl crate::tree::RetainedState for DecorationGradientCache {
    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

impl DecorationGradientCache {
    fn resolve(
        &self,
        decoration: &Rc<BoxDecoration>,
        rect: Rect,
        direction: TextDirection,
    ) -> Option<Brush> {
        let mut cached = self.0.borrow_mut();
        // Flutter's retained box painter reuses a shader at the same rect
        // even if only the ambient direction changed. Direction resolves
        // again on a new rect or after the decoration is replaced.
        if let Some(cached) = cached.as_ref()
            && cached.rect == rect
            && (Rc::ptr_eq(&cached.source, decoration) || cached.source == *decoration)
        {
            return Some(cached.gradient.clone());
        }
        let gradient = decoration.resolve_aligned_gradient(rect, direction)?;
        *cached = Some(CachedGradient {
            source: decoration.clone(),
            rect,
            gradient: gradient.clone(),
        });
        Some(gradient)
    }
}

/// Flutter `DecoratedBox` with a [`BoxDecoration`] and a
/// [`DecorationPosition`]: the decoration paints at the child's size, its
/// shadows blurred by `BoxShadow.blurSigma`.
///
/// Shadows follow their `blurStyle`, the background fill takes the
/// background blend mode, and the image nine-slices with `centerSlice` and
/// mirrors under a right-to-left [`Directionality`](crate::Directionality)
/// with `matchTextDirection`.
pub(crate) fn decorated(
    decoration: BoxDecoration,
    position: DecorationPosition,
    child: Widget,
) -> Widget {
    let decoration = Rc::new(decoration);
    decorated_with_source(
        decoration.clone(),
        decoration,
        position,
        PainterContent::Stack(child),
    )
}

pub(crate) fn decorated_box(
    decoration: BoxDecoration,
    position: DecorationPosition,
    size: Option<Size>,
    child: Option<Widget>,
) -> Widget {
    let decoration = Rc::new(decoration);
    decorated_with_source(
        decoration.clone(),
        decoration,
        position,
        PainterContent::Direct { size, child },
    )
}

#[derive(Clone)]
enum PainterContent {
    Stack(Widget),
    Direct {
        size: Option<Size>,
        child: Option<Widget>,
    },
}

thread_local! {
    // This local key belongs only to the internal painter, never to app content.
    static DECORATION_PAINTER_KEY: incular_core::UniqueKey = incular_core::UniqueKey::new();
}

fn decorated_with_source(
    decoration: Rc<BoxDecoration>,
    source: Rc<BoxDecoration>,
    position: DecorationPosition,
    content: PainterContent,
) -> Widget {
    let needs_direction = decoration.direction_requirement(false);
    if let Some(requirement) = needs_direction
        && matches!(&content, PainterContent::Stack(_))
    {
        return crate::Builder::new(move |context| {
            let direction = context
                .text_direction()
                .expect("validated directional DecoratedBox");
            decorated_with_source(
                Rc::new(
                    decoration
                        .as_ref()
                        .clone()
                        .resolved_for_direction(direction),
                ),
                source.clone(),
                position,
                content.clone(),
            )
        })
        .require_directionality(requirement)
        .into();
    }
    // A uniform logical border does not require direction to paint.
    let decoration = if needs_direction.is_none() && decoration.directional_border.is_some() {
        Rc::new(
            decoration
                .as_ref()
                .clone()
                .resolved_for_direction(TextDirection::Ltr),
        )
    } else {
        decoration
    };
    let hit_decoration = decoration.clone();
    // Whether hosted by a stack or the decorated render object, painting
    // gets tight constraints of exactly the content box's final size.
    let has_aligned_gradient = decoration.has_aligned_gradient();
    let build_paint = move |cache: Option<&DecorationGradientCache>,
                            context: &crate::BuildContext<'_>,
                            constraints: incular_config::Constraints| {
        // Scope-dependent paint belongs in the painter, not in a wrapper
        // that would replace the independently mounted content subtree.
        let decoration = if needs_direction.is_some() {
            let direction = context
                .text_direction()
                .expect("validated directional DecoratedBox");
            Cow::Owned(
                decoration
                    .as_ref()
                    .clone()
                    .resolved_for_direction(direction),
            )
        } else {
            Cow::Borrowed(decoration.as_ref())
        };
        let size = constraints.biggest();
        let rect = Rect::from_origin_size(Offset::ZERO, size);
        let rectangular = !decoration.box_shadow.is_empty()
            && decoration.shape == BoxShape::Rectangle
            && decoration
                .rounded_box(rect)
                .is_some_and(|rrect| rrect.radii.is_zero());
        let disable_shadow_blur = cfg!(debug_assertions)
            && !decoration.box_shadow.is_empty()
            && context
                .depend_on::<DebugDisableBoxShadowBlur>()
                .is_some_and(|setting| setting.0);
        // Shadows plus at most three layers pushed below: background, image, border.
        let mut layers = Vec::with_capacity(decoration.box_shadow.len() + 3);
        layers.extend(decoration.box_shadow.iter().map(|shadow| {
            if disable_shadow_blur {
                return CustomPaint::new(size, decoration.paint_shadow(size, shadow)).into();
            }
            let mask_bounds = rectangular
                .then(|| shadow.paint_bounds(rect))
                .filter(|bounds| bounds.size.width > 0. && bounds.size.height > 0.);
            super::box_shadow_values::styled_shadow(size, shadow, mask_bounds, |paint| {
                decoration.paint_shadow(size, paint)
            })
        }));
        let aligned = cache.and_then(|cache| {
            let direction = context.text_direction().unwrap_or(TextDirection::Ltr);
            cache.resolve(&source, rect, direction)
        });
        if let Some(background) = decoration.paint_background_with_gradient(rect, aligned) {
            let background: Widget = CustomPaint::new(size, background).into();
            // Flutter `_getBackgroundPaint`: the fill alone takes the
            // background blend mode, against what is painted below it.
            layers.push(match decoration.background_blend_mode {
                Some(mode) => Widget::blend(mode, background),
                None => background,
            });
        }
        if let Some(image) = &decoration.image {
            let mut painted = decoration_image_widget(image);
            if let Some(clip) = decoration.image_clip(Rect::from_origin_size(Offset::ZERO, size)) {
                painted = ClipPath::new(Arc::new(clip), painted).into();
            }
            layers.push(Positioned::fill(painted).into());
        }
        let border = if source.directional_border.is_some() || source.custom_border.is_some() {
            source.paint_border_for_direction(size, context.text_direction())
        } else {
            decoration.paint_border(size)
        };
        if let Some(border) = border {
            layers.push(CustomPaint::new(size, border).into());
        }
        // Shadows extend past the box, and Flutter's decoration painter
        // never clips them: no stack clip here or around the child.
        Stack::new(layers).clip_behavior(Clip::None).into()
    };
    let painted: Widget = if has_aligned_gradient {
        Widget::retained_builder(
            |_| DecorationGradientCache::default(),
            move |cache, context, constraints| build_paint(Some(cache), context, constraints),
            true,
        )
    } else {
        LayoutBuilder::new(move |context, constraints| build_paint(None, context, constraints))
            .into()
    };
    match content {
        PainterContent::Stack(child) => Widget::decorated_with_hit(
            None,
            None,
            None,
            CornerRadii::ZERO,
            Some(retained_paint_order_stack(painted, child, position)),
            Some(hit_decoration),
        ),
        PainterContent::Direct { size, child } => attach_decoration_painter(
            Widget::decorated_with_hit(
                size,
                None,
                None,
                CornerRadii::ZERO,
                child,
                Some(hit_decoration),
            ),
            painted,
            position,
        ),
    }
}

/// A decoration painter is kept apart from the application child, so moving
/// it between foreground and background cannot remount the content.
pub(crate) fn attach_decoration_painter(
    mut widget: Widget,
    painted: Widget,
    position: DecorationPosition,
) -> Widget {
    let painter =
        Widget::from(IgnorePointer::new(painted)).with_key(DECORATION_PAINTER_KEY.with(|key| *key));
    if let crate::tree::WidgetKind::Decorated {
        paint_child,
        paint_position,
        ..
    } = widget.kind_mut()
    {
        *paint_child = Some(painter);
        *paint_position = position;
    }
    widget
}

/// The paint and content slots belong to this private stack. Stable slot
/// keys keep an app's unkeyed content mounted when only paint order changes,
/// without replacing or claiming an app-supplied key.
pub(super) fn retained_paint_order_stack(
    painted: Widget,
    child: Widget,
    position: DecorationPosition,
) -> Widget {
    // The decoration never takes a hit from the child it decorates.
    let layer = Widget::from(Positioned::fill(IgnorePointer::new(painted))).with_key(0_u64);
    let content = Widget::from(crate::SizedBox::new().child(child)).with_key(1_u64);
    let children = match position {
        DecorationPosition::Background => [layer, content],
        DecorationPosition::Foreground => [content, layer],
    };
    Stack::new(children)
        .fit(StackFit::Passthrough)
        .clip_behavior(Clip::None)
        .into()
}

impl Border {
    /// The outside outline of a box border, independent of its paint shape.
    #[must_use]
    pub fn outer_path(self, rect: Rect) -> Path {
        rect_path(rect)
    }

    /// The outline inside the stroke insets of each physical side.
    #[must_use]
    pub fn inner_path(self, rect: Rect) -> Path {
        rect_path(deflate_sides(rect, self.dimensions()))
    }

    /// Paints this border within `rect`, returning whether any stroke was drawn.
    #[must_use]
    pub fn paint(
        self,
        canvas: &mut Canvas,
        rect: Rect,
        shape: BoxShape,
        radius: Option<BorderRadius>,
    ) -> bool {
        paint_box_border(canvas, rect, self, shape, radius, false)
    }
}

impl BorderDirectional {
    /// The outside outline is independent of text direction.
    #[must_use]
    pub fn outer_path(self, rect: Rect) -> Path {
        rect_path(rect)
    }

    /// The outline inside the stroke insets resolved in the given direction.
    #[must_use]
    pub fn inner_path(self, rect: Rect, direction: TextDirection) -> Path {
        self.resolve(direction).inner_path(rect)
    }

    /// Paints this border using the logical leading and trailing edges.
    ///
    /// # Panics
    ///
    /// Panics if a visible non-uniform border is painted without a direction.
    #[must_use]
    pub fn paint(
        self,
        canvas: &mut Canvas,
        rect: Rect,
        direction: Option<TextDirection>,
        shape: BoxShape,
        radius: Option<BorderRadius>,
    ) -> bool {
        let physical = self.resolve(direction.unwrap_or(TextDirection::Ltr));
        if direction.is_none() && !physical.is_uniform() {
            if [self.top, self.start, self.end, self.bottom]
                .iter()
                .all(|side| side.style == BorderStyle::None)
            {
                return false;
            }
            panic!("non-uniform directional borders require a text direction");
        }
        paint_box_border(canvas, rect, physical, shape, radius, true)
    }
}

fn paint_box_border(
    canvas: &mut Canvas,
    rect: Rect,
    border: Border,
    shape: BoxShape,
    configured_radius: Option<BorderRadius>,
    directional: bool,
) -> bool {
    let radius = configured_radius.filter(|radius| *radius != BorderRadius::default());
    if border.is_uniform() {
        let side = border.top;
        if side.style == BorderStyle::None {
            return false;
        }
        match (shape, radius) {
            (BoxShape::Circle, _) => {
                // `_paintUniformBorderWithCircle`.
                debug_assert!(
                    configured_radius.is_none(),
                    "a circle cannot have a border radius"
                );
                let radius = (shortest_side(rect) + side.stroke_offset()) / 2.0;
                stroke(canvas, &side, circle_path(center(rect), radius));
            }
            (BoxShape::Rectangle, Some(radius)) => {
                // `_paintUniformBorderWithRadius`.
                if side.width == 0.0 {
                    stroke(canvas, &side, rrect_path(rect, radius));
                } else {
                    let outer = inflate_rrect(rect, radius, EdgeInsets::all(side.stroke_outset()));
                    let inner = deflate_rrect(rect, radius, EdgeInsets::all(side.stroke_inset()));
                    fill_between(canvas, outer, inner, side.color);
                }
            }
            (BoxShape::Rectangle, None) => {
                // `_paintUniformBorderWithRectangle`.
                let path = rect_path(inflate(rect, side.stroke_offset() / 2.0));
                stroke(canvas, &side, path);
            }
        }
        return true;
    }
    let sides = [border.top, border.right, border.bottom, border.left];
    if sides.iter().all(|side| side.style == BorderStyle::None) {
        return false;
    }
    let mut visible = sides
        .iter()
        .filter(|side| side.style != BorderStyle::None)
        .map(|side| side.color);
    let first = visible.next().expect("a side is visible");
    let one_color = visible.all(|color| color == first);
    let hairline = sides
        .iter()
        .any(|side| side.style == BorderStyle::Solid && side.width == 0.0);
    if one_color && !hairline && (shape == BoxShape::Circle || radius.is_some()) {
        // `BoxBorder.paintNonUniformBorder`.
        debug_assert!(
            shape != BoxShape::Circle || configured_radius.is_none(),
            "a circle cannot have a border radius"
        );
        let (box_rect, radius) = match shape {
            BoxShape::Circle => (
                circle_rect(center(rect), shortest_side(rect) / 2.0),
                BorderRadius::all(Radius::circular(rect.size.width)),
            ),
            BoxShape::Rectangle => (rect, radius.unwrap_or_default()),
        };
        let visible_side = |side: BorderSide| {
            if side.style == BorderStyle::None {
                BorderSide::NONE
            } else {
                side
            }
        };
        let [top, right, bottom, left] = sides.map(visible_side);
        let inner = deflate_rrect(
            box_rect,
            radius,
            EdgeInsets::only(
                left.stroke_inset(),
                top.stroke_inset(),
                right.stroke_inset(),
                bottom.stroke_inset(),
            ),
        );
        let outer = inflate_rrect(
            box_rect,
            radius,
            EdgeInsets::only(
                left.stroke_outset(),
                top.stroke_outset(),
                right.stroke_outset(),
                bottom.stroke_outset(),
            ),
        );
        fill_between(canvas, outer, inner, first);
        return true;
    }

    // This four-path fallback describes a square, inside-aligned border
    // only. Flutter reports unsupported combinations in debug builds
    // rather than silently substituting different geometry.
    debug_assert!(
        !hairline || radius.is_none(),
        "a non-uniform hairline border requires zero or no border radius"
    );
    debug_assert!(
        (if directional {
            configured_radius
        } else {
            radius
        })
        .is_none(),
        "a non-uniform rounded border requires uniform visible colors"
    );
    debug_assert!(
        shape == BoxShape::Rectangle,
        "a non-uniform circle border requires uniform visible colors and non-hairline widths"
    );
    debug_assert!(
        sides.iter().all(|side| side.stroke_align == -1.0),
        "A Border can only draw strokeAlign different than\nBorderSide.strokeAlignInside on borders with uniform colors.\n"
    );
    paint_border_sides(canvas, rect, border);
    true
}

/// Flutter `paintBorder`: each solid side as a trapezoid meeting its
/// neighbours on the diagonals, or a hairline for a zero width.
pub(super) fn paint_border_sides(canvas: &mut Canvas, rect: Rect, border: Border) {
    let (left, top) = (rect.origin.x, rect.origin.y);
    let (right, bottom) = (left + rect.size.width, top + rect.size.height);
    let Border {
        top: t,
        right: r,
        bottom: b,
        left: l,
    } = border;
    let sides = [
        (
            t,
            [
                Offset::new(left, top),
                Offset::new(right, top),
                Offset::new(right - r.width, top + t.width),
                Offset::new(left + l.width, top + t.width),
            ],
        ),
        (
            r,
            [
                Offset::new(right, top),
                Offset::new(right, bottom),
                Offset::new(right - r.width, bottom - b.width),
                Offset::new(right - r.width, top + t.width),
            ],
        ),
        (
            b,
            [
                Offset::new(right, bottom),
                Offset::new(left, bottom),
                Offset::new(left + l.width, bottom - b.width),
                Offset::new(right - r.width, bottom - b.width),
            ],
        ),
        (
            l,
            [
                Offset::new(left, bottom),
                Offset::new(left, top),
                Offset::new(left + l.width, top + t.width),
                Offset::new(left + l.width, bottom - b.width),
            ],
        ),
    ];
    for (side, points) in sides {
        if side.style == BorderStyle::None {
            continue;
        }
        let mut builder = Path::builder();
        builder.move_to(points[0]).line_to(points[1]);
        if side.width == 0.0 {
            stroke(canvas, &side, builder.build());
        } else {
            builder.line_to(points[2]).line_to(points[3]).close();
            canvas.fill_path(Arc::new(builder.build()), side.color, FillRule::NonZero);
        }
    }
}

/// `BorderSide.toPaint` applied to a path.
fn stroke(canvas: &mut Canvas, side: &BorderSide, path: Path) {
    canvas.draw_path(Arc::new(path), &side.to_paint(), FillRule::NonZero);
}

/// `Canvas.drawDRRect`: the area inside `outer` and outside `inner`.
pub(super) fn fill_between(canvas: &mut Canvas, outer: Path, inner: Path, color: Color) {
    let mut builder = Path::builder();
    builder.append(&outer).append(&inner);
    canvas.fill_path(Arc::new(builder.build()), color, FillRule::EvenOdd);
}

fn center(rect: Rect) -> Offset {
    Offset::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

fn shortest_side(rect: Rect) -> f32 {
    rect.size.width.min(rect.size.height)
}

/// Flutter `Rect.fromCircle`.
fn circle_rect(center: Offset, radius: f32) -> Rect {
    Rect::from_origin_size(
        Offset::new(center.x - radius, center.y - radius),
        Size::new(2.0 * radius, 2.0 * radius),
    )
}

fn circle_path(center: Offset, radius: f32) -> Path {
    let mut builder = Path::builder();
    builder.rounded_rect(circle_rect(center, radius), CornerRadii::uniform(radius));
    builder.build()
}

fn rect_path(rect: Rect) -> Path {
    let mut builder = Path::builder();
    builder.rounded_rect(rect, CornerRadii::ZERO);
    builder.build()
}

/// Flutter `Rect.inflate`; a negative `delta` deflates.
fn inflate(rect: Rect, delta: f32) -> Rect {
    inflate_sides(rect, EdgeInsets::all(delta))
}

/// Flutter `EdgeInsets.inflateRect`.
fn inflate_sides(rect: Rect, insets: EdgeInsets) -> Rect {
    Rect::from_origin_size(
        Offset::new(rect.origin.x - insets.left, rect.origin.y - insets.top),
        Size::new(
            rect.size.width + insets.left + insets.right,
            rect.size.height + insets.top + insets.bottom,
        ),
    )
}

/// Flutter `EdgeInsets.deflateRect`.
fn deflate_sides(rect: Rect, insets: EdgeInsets) -> Rect {
    inflate_sides(
        rect,
        EdgeInsets::only(-insets.left, -insets.top, -insets.right, -insets.bottom),
    )
}

/// `BorderRadius.toRRect(rect)` as a path with elliptical corners.
pub(crate) fn rrect_path(rect: Rect, radius: BorderRadius) -> Path {
    Path::elliptical_rounded_rect(
        rect,
        clockwise_radii(radius).map(|radius| [radius.x, radius.y]),
    )
}

fn clockwise_radii(radius: BorderRadius) -> [Radius; 4] {
    [
        radius.top_left,
        radius.top_right,
        radius.bottom_right,
        radius.bottom_left,
    ]
}

/// Flutter `EdgeInsets.inflateRRect`: the rectangle grows by `insets` and
/// each corner radius by the two sides that meet there.
pub(super) fn inflate_rrect(rect: Rect, radius: BorderRadius, insets: EdgeInsets) -> Path {
    radius.to_rounded_rect(rect).inflated_paint_path(insets)
}

/// Flutter `EdgeInsets.deflateRRect`.
pub(super) fn deflate_rrect(rect: Rect, radius: BorderRadius, insets: EdgeInsets) -> Path {
    inflate_rrect(rect, radius, -insets)
}

/// Scale all corners together until adjacent radii fit on every side.
fn normalized_radii(size: Size, radii: [Radius; 4]) -> [(f32, f32); 4] {
    let (width, height) = (size.width.max(0.0), size.height.max(0.0));
    let [tl, tr, br, bl] = radii.map(|r| (r.x.max(0.0), r.y.max(0.0)));
    let mut scale: f32 = 1.0;
    for (sum, limit) in [
        (tl.0 + tr.0, width),
        (bl.0 + br.0, width),
        (tl.1 + bl.1, height),
        (tr.1 + br.1, height),
    ] {
        if sum > limit && sum > 0.0 {
            scale = scale.min(limit / sum);
        }
    }
    [tl, tr, br, bl].map(|(x, y)| (x * scale, y * scale))
}

/// The inputs of Flutter's `paintImage` (`painting/decoration_image.dart`)
/// that the plain image widget does not cover: a nine-slice center and a
/// horizontal flip.
#[derive(Clone, Debug)]
pub(crate) struct ImagePaint {
    pub(crate) image: incular_image::ImageHandle,
    pub(crate) scale: f32,
    pub(crate) fit: Option<crate::tree::ImageFit>,
    pub(crate) alignment: incular_config::Alignment,
    /// In logical image pixels (decoded pixels divided by `scale`).
    pub(crate) center_slice: Option<Rect>,
    pub(crate) repeat: crate::ImageRepeat,
    pub(crate) flip_horizontally: bool,
    pub(crate) sampling: incular_rendering::ImageSampling,
    pub(crate) is_anti_alias: bool,
    pub(crate) opacity: f32,
}

/// Flutter `_generateImageTileRects`.
fn image_tile_rects(output: Rect, fundamental: Rect, repeat: crate::ImageRepeat) -> Vec<Rect> {
    use crate::ImageRepeat;
    let (stride_x, stride_y) = (fundamental.size.width, fundamental.size.height);
    let (mut start_x, mut stop_x, mut start_y, mut stop_y) = (0, 0, 0, 0);
    if stride_x > 0.0 && matches!(repeat, ImageRepeat::Repeat | ImageRepeat::RepeatX) {
        start_x = ((output.origin.x - fundamental.origin.x) / stride_x).floor() as i32;
        stop_x = ((output.origin.x + output.size.width
            - (fundamental.origin.x + fundamental.size.width))
            / stride_x)
            .ceil() as i32;
    }
    if stride_y > 0.0 && matches!(repeat, ImageRepeat::Repeat | ImageRepeat::RepeatY) {
        start_y = ((output.origin.y - fundamental.origin.y) / stride_y).floor() as i32;
        stop_y = ((output.origin.y + output.size.height
            - (fundamental.origin.y + fundamental.size.height))
            / stride_y)
            .ceil() as i32;
    }
    let count = (i64::from(stop_x) - i64::from(start_x) + 1).max(0)
        * (i64::from(stop_y) - i64::from(start_y) + 1).max(0);
    let mut tiles = Vec::with_capacity(count.min(16_384) as usize);
    for i in start_x..=stop_x {
        for j in start_y..=stop_y {
            if tiles.len() >= 16_384 {
                return tiles;
            }
            tiles.push(Rect::from_origin_size(
                Offset::new(
                    fundamental.origin.x + i as f32 * stride_x,
                    fundamental.origin.y + j as f32 * stride_y,
                ),
                fundamental.size,
            ));
        }
    }
    tiles
}

/// Skia `drawImageNine`: corners unscaled (one decoded pixel is `1 / scale`
/// logical pixels), edges stretched along one axis, the center along both.
/// Corners that do not fit shrink proportionally.
fn paint_nine(
    canvas: &mut Canvas,
    paint: &ImagePaint,
    center: Rect,
    destination: Rect,
    pixels: Size,
) {
    let scale = paint.scale.max(0.001);
    // Flutter rounds the scaled center's four edges to decoded pixels.
    let left = (center.origin.x * scale).round();
    let top = (center.origin.y * scale).round();
    let right = ((center.origin.x + center.size.width) * scale).round();
    let bottom = ((center.origin.y + center.size.height) * scale).round();
    if left < 0.0 || top < 0.0 || right > pixels.width || bottom > pixels.height {
        // The pinned Flutter software rasterizer falls back to a whole-image
        // draw when any edge of the center is outside the decoded bitmap.
        canvas.image_with_paint(
            paint.image.clone(),
            Rect::from_origin_size(Offset::ZERO, pixels),
            destination,
            paint.sampling,
            false,
            paint.opacity,
        );
        return;
    }
    let split = |start: f32, end: f32, total: f32, origin: f32, extent: f32| {
        let (low, high) = (start / scale, (total - end) / scale);
        let edge = origin + extent;
        let (first, second) = if low + high >= extent && low + high > 0.0 {
            // The borders meet at one shared edge. Computing each side
            // separately can put them out of order by a rounding unit.
            let split = origin + extent * (low / (low + high));
            (split, split)
        } else {
            let first = origin + low;
            (first, (edge - high).max(first))
        };
        ([0.0, start, end, total], [origin, first, second, edge])
    };
    let (sx, dx) = split(
        left,
        right,
        pixels.width,
        destination.origin.x,
        destination.size.width,
    );
    let (sy, dy) = split(
        top,
        bottom,
        pixels.height,
        destination.origin.y,
        destination.size.height,
    );
    // A nine-slice edge stretches only its own source texels. Texture
    // filtering must not sample a neighboring patch just across that edge.
    let sampling = match paint.sampling {
        incular_rendering::ImageSampling::Nearest => incular_rendering::ImageSampling::Nearest,
        _ => incular_rendering::ImageSampling::LinearClamped,
    };
    for row in 0..3 {
        for column in 0..3 {
            let source = Rect::from_origin_size(
                Offset::new(sx[column], sy[row]),
                Size::new(sx[column + 1] - sx[column], sy[row + 1] - sy[row]),
            );
            let target = Rect::from_origin_size(
                Offset::new(dx[column], dy[row]),
                Size::new(dx[column + 1] - dx[column], dy[row + 1] - dy[row]),
            );
            if source.size.width > 0.0
                && source.size.height > 0.0
                && target.size.width > 0.0
                && target.size.height > 0.0
            {
                canvas.image_with_paint(
                    paint.image.clone(),
                    source,
                    target,
                    sampling,
                    false,
                    paint.opacity,
                );
            }
        }
    }
}

/// Flutter `paintImage` into `rect`, with nine-slicing and the horizontal
/// flip of `matchTextDirection`.
pub(crate) fn paint_image(paint: &ImagePaint, rect: Rect) -> DisplayList {
    let mut canvas = Canvas::default();
    if rect.size.width <= 0.0 || rect.size.height <= 0.0 {
        return canvas.finish();
    }
    let decoded = paint.image.decoded();
    let pixels = Size::new(decoded.width() as f32, decoded.height() as f32);
    let scale = paint.scale.max(0.001);
    let border = paint.center_slice.map(|slice| {
        // A center can be larger than the decoded image in logical units.
        Offset::new(
            pixels.width / scale - slice.size.width,
            pixels.height / scale - slice.size.height,
        )
    });
    let output = rect.size;
    let (input, fit_output) = match border {
        Some(border) => (
            Size::new(
                (pixels.width - border.x * scale).max(0.0),
                (pixels.height - border.y * scale).max(0.0),
            ),
            // A destination smaller than a slice border has no stretchable
            // center on that axis. Flutter fits that empty center, then adds
            // the fixed borders back. Do not construct a negative Size.
            Size::new(
                (output.width - border.x).max(0.0),
                (output.height - border.y).max(0.0),
            ),
        ),
        None => (pixels, output),
    };
    let fit = paint.fit.unwrap_or(if paint.center_slice.is_none() {
        crate::tree::ImageFit::ScaleDown
    } else {
        crate::tree::ImageFit::Fill
    });
    let crate::FittedSizes {
        source,
        destination,
    } = crate::apply_box_fit(
        fit,
        Size::new(input.width / scale, input.height / scale),
        fit_output,
    );
    let source = Size::new(source.width * scale, source.height * scale);
    let mut destination = destination;
    if let Some(border) = border {
        let width = destination.width + border.x;
        let height = destination.height + border.y;
        if width <= 0.0 || height <= 0.0 {
            return canvas.finish();
        }
        destination = Size::new(width, height);
    }
    let mut repeat = paint.repeat;
    if repeat != crate::ImageRepeat::NoRepeat && destination == output {
        repeat = crate::ImageRepeat::NoRepeat;
    }
    let half_width = (output.width - destination.width) / 2.0;
    let half_height = (output.height - destination.height) / 2.0;
    let alignment_x = if paint.flip_horizontally {
        -paint.alignment.x
    } else {
        paint.alignment.x
    };
    let destination_rect = Rect::from_origin_size(
        Offset::new(
            rect.origin.x + half_width + alignment_x * half_width,
            rect.origin.y + half_height + paint.alignment.y * half_height,
        ),
        destination,
    );
    let mut saves = 0;
    if repeat != crate::ImageRepeat::NoRepeat {
        // Flutter's paintImage uses Canvas.clipRect's antialiased default
        // independently of the sample's own geometric coverage.
        canvas.save_clip_rrect(RRect::uniform(rect, 0.0));
        saves += 1;
    }
    if paint.flip_horizontally {
        let dx = rect.origin.x + rect.size.width / 2.0;
        canvas.save_transform(
            incular_core::Transform::translation(Offset::new(dx, 0.0))
                .then(incular_core::Transform::scale_non_uniform(-1.0, 1.0))
                .then(incular_core::Transform::translation(Offset::new(-dx, 0.0))),
        );
        saves += 1;
    }
    // `Alignment.inscribe(sourceSize, Offset.zero & inputSize)`.
    let half_x = (input.width - source.width) / 2.0;
    let half_y = (input.height - source.height) / 2.0;
    let source_rect = Rect::from_origin_size(
        Offset::new(
            half_x + paint.alignment.x * half_x,
            half_y + paint.alignment.y * half_y,
        ),
        source,
    );
    let mut paint_tile = |tile: Rect| match paint.center_slice {
        None => {
            canvas.image_with_paint(
                paint.image.clone(),
                source_rect,
                tile,
                paint.sampling,
                paint.is_anti_alias,
                paint.opacity,
            );
        }
        Some(center) => paint_nine(&mut canvas, paint, center, tile, pixels),
    };
    if repeat == crate::ImageRepeat::NoRepeat {
        paint_tile(destination_rect);
    } else {
        for tile in image_tile_rects(rect, destination_rect, repeat) {
            paint_tile(tile);
        }
    }
    for _ in 0..saves {
        canvas.restore();
    }
    canvas.finish()
}

/// Paint a decoration's image over its allocated box.
fn painted_image(paint: ImagePaint) -> Widget {
    LayoutBuilder::new(move |_, constraints| {
        let size = constraints.biggest();
        let list = paint_image(&paint, Rect::from_origin_size(Offset::ZERO, size));
        let bounds = crate::tree::image_picture_bounds(list.commands());
        Widget::tight_picture(size, list, bounds)
    })
    .into()
}
