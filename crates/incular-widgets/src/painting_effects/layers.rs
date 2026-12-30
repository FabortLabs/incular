//! Retained layer, clipping, physical-model, and grid descriptors.

use std::{cell::RefCell, fmt, rc::Rc, sync::Arc};

use incular_config::{Clip, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{
    Canvas, CornerRadii, DisplayList, FillRule, PaintCommand, Path, RRect, RSuperellipse, Stroke,
};
use typed_builder::TypedBuilder;

use crate::layout::ClipDelegate;

use super::{
    BorderRadiusGeometry, OvalBorder, ShapeBorder, ShapeBorderClipper,
    decoration::{BorderSide, BoxShape},
};
use crate::{
    ClipPath, ClipRRect, ClipReclip, ClipShape, CustomClipper, CustomPaint, CustomPainter,
    Positioned, Stack, StackFit, Widget,
};

/// Controls capture when an embedded platform surface cannot be rasterized.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SnapshotMode {
    /// Keep painting live if a platform view is encountered.
    Permissive,
    /// Report an error if a platform view is encountered.
    #[default]
    Normal,
    /// Capture the framework painters, omitting embedded platform surfaces.
    Forced,
}

/// A repaint boundary that can present an immutable raster of its child.
/// Snapshotting is disabled until enabled by an attached controller.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct SnapshotWidget {
    #[builder(setter(into))]
    child: Widget,
    #[builder(default, setter(strip_option))]
    controller: Option<super::SnapshotController>,
    #[builder(default = false)]
    autoresize: bool,
    #[builder(default)]
    mode: SnapshotMode,
    #[builder(default, setter(strip_option))]
    painter: Option<super::SnapshotPainterHandle>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SnapshotConfig {
    pub(crate) controller: super::SnapshotController,
    pub(crate) revision: u64,
    pub(crate) allow: bool,
    pub(crate) pixel_ratio: f64,
    pub(crate) autoresize: bool,
    pub(crate) mode: SnapshotMode,
    pub(crate) painter: Option<super::SnapshotPainterHandle>,
}

impl SnapshotWidget {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            controller: None,
            autoresize: false,
            mode: SnapshotMode::Normal,
            painter: None,
        }
    }

    #[must_use]
    pub fn with_controller(
        controller: super::SnapshotController,
        child: impl Into<Widget>,
    ) -> Self {
        Self::new(child).controller(controller)
    }

    #[must_use]
    pub fn controller(mut self, controller: super::SnapshotController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Recapture on child layout size changes while snapshotting is enabled.
    /// The default reuses the image and stretches it to the new size.
    #[must_use]
    pub fn autoresize(mut self, autoresize: bool) -> Self {
        self.autoresize = autoresize;
        self
    }

    #[must_use]
    pub fn mode(mut self, mode: SnapshotMode) -> Self {
        self.mode = mode;
        self
    }

    #[must_use]
    pub fn painter(mut self, painter: super::SnapshotPainterHandle) -> Self {
        self.painter = Some(painter);
        self
    }
}

impl From<SnapshotWidget> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: SnapshotWidget) -> Self {
        if value.controller.is_none() && value.painter.is_none() {
            return crate::layout::RepaintBoundary::new(value.child).into();
        }
        let controller = value.controller.unwrap_or_default();
        crate::Builder::new(move |context| {
            let revision = controller.track_revision();
            let allow = controller.allow_snapshotting();
            let pixel_ratio = if allow {
                crate::MediaQuery::device_pixel_ratio_of(context)
            } else {
                1.
            };
            Widget::repaint_boundary_with(
                value.child.clone(),
                None,
                Some(SnapshotConfig {
                    controller: controller.clone(),
                    revision,
                    allow,
                    pixel_ratio,
                    autoresize: value.autoresize,
                    mode: value.mode,
                    painter: value.painter.clone(),
                }),
            )
        })
        .into()
    }
}

/// Clips its child using a rounded superellipse (squircle) shape.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct ClipRSuperellipse {
    #[builder(
        default = 0.0,
        setter(transform = |radius: f32| radius.max(0.0))
    )]
    pub(super) radius: f32,
    #[builder(default, setter(strip_option, into))]
    border_radius: Option<BorderRadiusGeometry>,
    #[builder(default, setter(strip_option))]
    clipper: Option<ClipDelegate>,
    #[builder(default = Clip::AntiAlias)]
    pub(super) clip_behavior: Clip,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl ClipRSuperellipse {
    #[must_use]
    pub fn new(radius: f32, child: impl Into<Widget>) -> Self {
        Self::without_child(radius).child(child)
    }

    /// Creates an empty clip proxy that takes the incoming minimum size.
    #[must_use]
    pub fn without_child(radius: f32) -> Self {
        Self {
            radius: radius.max(0.0),
            border_radius: None,
            clipper: None,
            clip_behavior: Clip::AntiAlias,
            child: None,
        }
    }

    /// Adds a child to an empty clip or replaces its existing child.
    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    /// Replaces the uniform radius with physical, directional or mixed
    /// corners, preserving both axes.
    #[must_use]
    pub fn border_radius(mut self, radius: impl Into<BorderRadiusGeometry>) -> Self {
        self.border_radius = Some(radius.into());
        self
    }

    /// Uses a custom rounded superellipse in place of the default corners.
    /// The delegate should return [`ClipShape::RSuperellipse`]. Pointer input
    /// is limited to its outer rectangle, even when painted clipping is off.
    #[must_use]
    pub fn clipper(mut self, clipper: ClipDelegate) -> Self {
        self.clipper = Some(clipper);
        self
    }

    /// Uses a concrete custom clipper without constructing a delegate first.
    #[must_use]
    pub fn custom_clipper(self, clipper: impl CustomClipper) -> Self {
        self.clipper(ClipDelegate::new(clipper))
    }

    #[must_use]
    pub fn clip_behavior(mut self, clip: Clip) -> Self {
        self.clip_behavior = clip;
        self
    }
}

#[derive(Clone, Copy, PartialEq)]
struct SuperellipseClipper(crate::BorderRadius);

impl CustomClipper for SuperellipseClipper {
    fn get_clip(&self, size: Size) -> ClipShape {
        let radius = self.0;
        let radii = [
            radius.top_left,
            radius.top_right,
            radius.bottom_right,
            radius.bottom_left,
        ]
        .map(|corner| Size {
            width: corner.x.max(0.),
            height: corner.y.max(0.),
        });
        ClipShape::RSuperellipse(RSuperellipse::new(
            Rect::from_origin_size(Offset::ZERO, size),
            radii,
        ))
    }

    fn should_reclip(&self, old: &Self) -> bool {
        self != old
    }
}

impl From<ClipRSuperellipse> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ClipRSuperellipse) -> Self {
        let radius = value
            .border_radius
            .unwrap_or_else(|| BorderRadiusGeometry::circular(value.radius));
        let custom = value.clipper.map(ClipDelegate::with_outer_rect_hit_testing);
        crate::Builder::new(move |context| {
            let clipper = custom.clone().unwrap_or_else(|| {
                let direction = match radius {
                    BorderRadiusGeometry::Physical(_) => TextDirection::Ltr,
                    _ => context.text_direction().unwrap_or(TextDirection::Ltr),
                };
                // The default clip changes painted corners, not the box hit area.
                ClipDelegate::new(SuperellipseClipper(radius.resolve(direction)))
                    .with_hit_testing(false)
            });
            let clip = ClipPath::builder()
                .clipper(clipper)
                .clip_behavior(value.clip_behavior);
            match &value.child {
                Some(child) => clip.child(child.clone()).build(),
                None => clip.build(),
            }
            .into()
        })
        .into()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DebugDisablePhysicalShadows(pub(crate) bool);

#[derive(Clone, PartialEq)]
enum PhysicalShadowOutline {
    Model {
        shape: BoxShape,
        corners: CornerRadii,
    },
    Path(PhysicalPath),
}

#[derive(Clone, PartialEq)]
struct PhysicalShadowStroke {
    outline: PhysicalShadowOutline,
    color: Color,
    width: f32,
}

impl CustomPainter for PhysicalShadowStroke {
    fn paint(&self, size: Size) -> DisplayList {
        if self.color.alpha == 0 || size.width <= 0. || size.height <= 0. {
            return DisplayList::default();
        }
        let path = match &self.outline {
            PhysicalShadowOutline::Path(path) => path.get(size),
            PhysicalShadowOutline::Model { shape, corners } => {
                let rect = Rect::from_origin_size(Offset::ZERO, size);
                match shape {
                    BoxShape::Circle => {
                        Arc::new(OvalBorder::new(BorderSide::NONE).outer_path(rect))
                    }
                    BoxShape::Rectangle => {
                        let mut path = Path::builder();
                        path.rounded_rect(rect, *corners);
                        Arc::new(path.build())
                    }
                }
            }
        };
        let mut canvas = Canvas::default();
        canvas.stroke_path(
            path,
            self.color,
            Stroke {
                width: self.width,
                ..Stroke::default()
            },
        );
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        let reclip = match (&self.outline, &old.outline) {
            (PhysicalShadowOutline::Path(next), PhysicalShadowOutline::Path(previous)) => {
                next.reclips_from(previous)
            }
            _ => self.outline != old.outline,
        };
        reclip || self.color != old.color || self.width != old.width
    }

    fn repaint_source(&self) -> Option<incular_core::reactivity::DependencySource> {
        match &self.outline {
            PhysicalShadowOutline::Path(path) => path.repaint_source(),
            _ => None,
        }
    }

    fn hit_test(&self, _: Offset) -> Option<bool> {
        Some(false)
    }
}

fn physical_debug_shadow(
    normal: Widget,
    fill: impl FnOnce() -> Widget,
    outline: PhysicalShadowOutline,
    elevation: f32,
    color: Color,
) -> Widget {
    if !cfg!(debug_assertions) || elevation <= 0. || color.alpha == 0 {
        return normal;
    }
    let stroke = CustomPaint::from_painter(
        Size::ZERO,
        PhysicalShadowStroke {
            outline,
            color,
            width: 2. * elevation,
        },
    )
    .into();
    let hard: Widget = Stack::new([stroke, fill()])
        .fit(StackFit::Passthrough)
        .clip_behavior(Clip::None)
        .into();
    crate::Builder::new(move |context| {
        if context
            .depend_on::<DebugDisablePhysicalShadows>()
            .is_some_and(|setting| setting.0)
        {
            hard.clone()
        } else {
            normal.clone()
        }
    })
    .into()
}

/// A physical layer widget with elevation, shadow, and corner radius.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct PhysicalModel {
    pub(crate) color: Color,
    #[builder(default = Color::BLACK)]
    pub(crate) shadow_color: Color,
    #[builder(
        default = 0.0,
        setter(transform = |elevation: f32| elevation.max(0.0))
    )]
    pub(crate) elevation: f32,
    #[builder(default = CornerRadii::default())]
    pub(crate) border_radius: CornerRadii,
    /// Flutter `shape`: a rectangle with `border_radius`, or a circle.
    #[builder(default = BoxShape::Rectangle)]
    pub(crate) shape: BoxShape,
    #[builder(default = Clip::None)]
    pub(crate) clip_behavior: Clip,
    #[builder(default, setter(strip_option, into))]
    pub(crate) child: Option<Widget>,
}

impl PhysicalModel {
    #[must_use]
    pub fn new(color: Color, child: impl Into<Widget>) -> Self {
        Self::with_optional_child(color, Some(child.into()))
    }

    pub(crate) fn with_optional_child(color: Color, child: Option<Widget>) -> Self {
        Self {
            color,
            shadow_color: Color::BLACK,
            elevation: 0.0,
            border_radius: CornerRadii::default(),
            shape: BoxShape::Rectangle,
            clip_behavior: Clip::None,
            child,
        }
    }

    /// Flutter `PhysicalModel.shape`; circles ignore `border_radius`.
    #[must_use]
    pub fn shape(mut self, shape: BoxShape) -> Self {
        self.shape = shape;
        self
    }

    #[must_use]
    pub fn shadow_color(mut self, color: Color) -> Self {
        self.shadow_color = color;
        self
    }

    #[must_use]
    pub fn elevation(mut self, elevation: f32) -> Self {
        self.elevation = elevation.max(0.0);
        self
    }

    #[must_use]
    pub fn border_radius(mut self, radius: CornerRadii) -> Self {
        self.border_radius = radius;
        self
    }

    #[must_use]
    pub fn clip_behavior(mut self, clip: Clip) -> Self {
        self.clip_behavior = clip;
        self
    }
}

impl From<PhysicalModel> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: PhysicalModel) -> Self {
        let Some(child) = value.child else {
            return childless_physical_surface();
        };
        let isolated = value.clip_behavior == Clip::AntiAliasWithSaveLayer;
        let fill_inside = if isolated {
            value.color
        } else {
            Color::TRANSPARENT
        };
        let child = physical_fill_in_clip(fill_inside, None, child);
        // The default physical outline clips paint but does not restrict
        // hit testing. Neither changing the clip mode nor adding a shadow
        // changes which subtree owns the child.
        let clip = ClipRRect::new(value.border_radius, child).clip_behavior(value.clip_behavior);
        let child: Widget = match value.shape {
            BoxShape::Circle => clip.analytic_physical_oval().into(),
            BoxShape::Rectangle => clip.into(),
        };
        let surface = |color| {
            CustomPaint::from_painter(
                Size::ZERO,
                PhysicalModelSurface {
                    shape: value.shape,
                    corners: value.border_radius,
                    color,
                },
            )
            .into()
        };
        let fill = if !isolated {
            value.color
        } else {
            Color::TRANSPARENT
        };
        let background = physical_elevation_background(
            value.elevation,
            value.shadow_color,
            || surface(Color::WHITE),
            surface(fill),
            PhysicalShadowOutline::Model {
                shape: value.shape,
                corners: value.border_radius,
            },
        );
        Stack::new([Positioned::fill(background).into(), child])
            .fit(StackFit::Passthrough)
            .clip_behavior(Clip::None)
            .into()
    }
}

#[derive(Clone, Copy, PartialEq)]
struct PhysicalModelSurface {
    shape: BoxShape,
    corners: CornerRadii,
    color: Color,
}

impl CustomPainter for PhysicalModelSurface {
    fn paint(&self, size: Size) -> DisplayList {
        if self.color.alpha == 0 || size.width <= 0. || size.height <= 0. {
            return DisplayList::default();
        }
        let rect = Rect::from_origin_size(Offset::ZERO, size);
        let mut canvas = Canvas::default();
        match self.shape {
            // Unlike BoxDecoration, the model uses the full width and height
            // for the ellipse, even on non-square boxes.
            BoxShape::Circle => {
                let path = OvalBorder::new(BorderSide::NONE).outer_path(rect);
                canvas.fill_path(Arc::new(path), self.color, FillRule::NonZero);
            }
            BoxShape::Rectangle => canvas.rrect(RRect::new(rect, self.corners), self.color),
        }
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }

    fn hit_test(&self, _: Offset) -> Option<bool> {
        Some(false)
    }
}

/// Flutter's directional light has a height of 600 and radius 800; the
/// spot shifts by the receiver's DPR-scaled elevation along +y. WGPU
/// approximates the resulting ambient and spot masks as two Gaussian
/// lobes instead of using the engine's tessellated shadow geometry.
fn physical_elevation_background(
    elevation: f32,
    color: Color,
    mask: impl FnOnce() -> Widget,
    fill: Widget,
    outline: PhysicalShadowOutline,
) -> Widget {
    if elevation <= 0. || color.alpha == 0 {
        return fill;
    }
    let mask = mask();
    let normal: Widget = crate::Builder::new({
        let fill = fill.clone();
        move |context| {
            let z = elevation * context.scale_factor() as f32;
            let (ambient, spot) = physical_shadow_tints(color);
            let ambient =
                Widget::drop_shadow_with_mode(Offset::ZERO, z * 0.22, ambient, true, mask.clone());
            let spot = Widget::drop_shadow_with_mode(
                Offset::new(0., z),
                z * (800. / 600. / 2.),
                spot,
                true,
                mask.clone(),
            );
            Stack::new([ambient, spot, fill.clone()])
                .fit(StackFit::Passthrough)
                .clip_behavior(Clip::None)
                .into()
        }
    })
    .into();
    physical_debug_shadow(normal, || fill, outline, elevation, color)
}

fn physical_shadow_tints(color: Color) -> (Color, Color) {
    // The ambient penumbra renderer peaks at the occluder boundary.
    // A Gaussian of the occluder mask has half coverage there.
    let ambient_alpha = (f32::from(color.alpha) * 0.039).floor() as u8;
    let ambient = Color::rgba(0, 0, 0, ambient_alpha.saturating_mul(2));

    // Widgets hand Flutter a raw shadow color, not the final spot color.
    // Match the engine's ambient/spot split and tonal transform before
    // asking WGPU to colorize the two masks.
    let alpha = f32::from(color.alpha / 4) / 255.;
    let min = color.red.min(color.green).min(color.blue);
    let max = color.red.max(color.green).max(color.blue);
    let luminance = (f32::from(min) + f32::from(max)) / 510.;
    let alpha_adjust = (2.6 + (-2.666_67 + 1.066_67 * alpha) * alpha) * alpha;
    let tonal = (3.544_762 + (-4.891_428 + 2.346_6 * luminance) * luminance) * luminance;
    let gray_alpha = alpha * (1. - 0.4 * luminance);
    let color_scale = (alpha_adjust * tonal).clamp(0., 1.) * (1. - gray_alpha);
    let spot_alpha = color_scale + gray_alpha;
    let rgb_scale = if spot_alpha > 0. {
        color_scale / spot_alpha
    } else {
        0.
    };
    let channel = |input| (f32::from(input) * rgb_scale).round() as u8;
    let spot = Color::rgba(
        channel(color.red),
        channel(color.green),
        channel(color.blue),
        (spot_alpha * 255.).round() as u8,
    );
    (ambient, spot)
}

/// The outline of a [`PhysicalShape`]: an absolute path, or a border
/// resolved against the physical surface's actual laid-out size.
#[derive(Clone)]
pub enum PhysicalShapeClipper {
    /// An absolute path in the surface's own coordinates.
    Path(Arc<Path>),
    /// A clipper that regenerates the border outline on resize.
    Shape(ShapeBorderClipper),
    /// A custom clipper, including one that issues live reclip signals.
    Custom(ClipDelegate),
}

impl fmt::Debug for PhysicalShapeClipper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Path(path) => f.debug_tuple("Path").field(path).finish(),
            Self::Custom(clipper) => f.debug_tuple("Custom").field(clipper).finish(),
            Self::Shape(clipper) => f
                .debug_struct("ShapeBorderClipper")
                .field("text_direction", &clipper.text_direction)
                .finish_non_exhaustive(),
        }
    }
}

impl PartialEq for PhysicalShapeClipper {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Path(a), Self::Path(b)) => a == b,
            (Self::Shape(a), Self::Shape(b)) => !a.should_reclip(b),
            (Self::Custom(a), Self::Custom(b)) => a == b,
            _ => false,
        }
    }
}

impl From<Arc<Path>> for PhysicalShapeClipper {
    fn from(path: Arc<Path>) -> Self {
        Self::Path(path)
    }
}

impl From<Path> for PhysicalShapeClipper {
    fn from(path: Path) -> Self {
        Self::Path(Arc::new(path))
    }
}

impl From<Box<Path>> for PhysicalShapeClipper {
    fn from(path: Box<Path>) -> Self {
        Self::Path(path.into())
    }
}

impl From<ShapeBorderClipper> for PhysicalShapeClipper {
    fn from(clipper: ShapeBorderClipper) -> Self {
        Self::Shape(clipper)
    }
}

impl From<ClipDelegate> for PhysicalShapeClipper {
    fn from(clipper: ClipDelegate) -> Self {
        Self::Custom(clipper)
    }
}

/// A path resolved for one local size.
type SizedPathCache = Rc<RefCell<Option<(Size, Arc<Path>)>>>;
/// A path resolved for one local size and clipper revision.
type RevisionedPathCache = Rc<RefCell<Option<(Size, u64, Arc<Path>)>>>;

#[derive(Clone)]
struct CustomPhysicalPath {
    delegate: ClipDelegate,
    cache: RevisionedPathCache,
}

impl CustomPhysicalPath {
    fn revision(&self) -> u64 {
        self.delegate
            .reclip_signal()
            .map_or(0, ClipReclip::revision)
    }

    fn get(&self, size: Size) -> Arc<Path> {
        let revision = self.revision();
        if let Some((_size, _revision, path)) = self
            .cache
            .borrow()
            .as_ref()
            .filter(|(old_size, old_revision, _)| *old_size == size && *old_revision == revision)
        {
            return path.clone();
        }
        let path = match self.delegate.clip(size) {
            ClipShape::Path(path) => path,
            ClipShape::Rect(rect) => {
                let mut path = Path::builder();
                path.rounded_rect(rect, CornerRadii::ZERO);
                Arc::new(path.build())
            }
            ClipShape::RRect(rrect) => {
                let mut path = Path::builder();
                path.rounded_rect(rrect.rect, rrect.radii);
                Arc::new(path.build())
            }
            ClipShape::Oval(rect) => Arc::new(OvalBorder::new(BorderSide::NONE).outer_path(rect)),
            ClipShape::RSuperellipse(shape) => Arc::new(shape.to_path()),
        };
        *self.cache.borrow_mut() = Some((size, revision, path.clone()));
        path
    }

    fn reclips_from(&self, old: &Self) -> bool {
        if Rc::ptr_eq(&self.cache, &old.cache) {
            return false;
        }
        if self.delegate.reclips_from(&old.delegate) {
            return true;
        }
        // Honor the replacement's decision for the current laid-out size,
        // even if an unrelated color update still needs to paint. Subsequent
        // resize or reclip notification resolves the new delegate.
        if let Some((size, _, path)) = old
            .cache
            .borrow()
            .as_ref()
            .filter(|(_, revision, _)| *revision == old.revision())
        {
            *self.cache.borrow_mut() = Some((*size, self.revision(), path.clone()));
        }
        false
    }
}

#[derive(Clone)]
enum PhysicalPath {
    Fixed(Arc<Path>),
    Custom(CustomPhysicalPath),
    Shape {
        clipper: ShapeBorderClipper,
        // The fill, hit clip, both shadow masks and diagnostic outline all
        // resolve from the same local size and share that resolved path.
        cache: SizedPathCache,
    },
}

impl PhysicalPath {
    fn new(clipper: PhysicalShapeClipper) -> Self {
        match clipper {
            PhysicalShapeClipper::Path(path) => Self::Fixed(path),
            PhysicalShapeClipper::Custom(delegate) => Self::Custom(CustomPhysicalPath {
                delegate,
                cache: Rc::new(RefCell::new(None)),
            }),
            PhysicalShapeClipper::Shape(clipper) => Self::Shape {
                clipper,
                cache: Rc::new(RefCell::new(None)),
            },
        }
    }

    fn get(&self, size: Size) -> Arc<Path> {
        match self {
            Self::Fixed(path) => path.clone(),
            Self::Custom(path) => path.get(size),
            Self::Shape { clipper, cache } => {
                if let Some((_, path)) = cache
                    .borrow()
                    .as_ref()
                    .filter(|(current, _)| *current == size)
                {
                    return path.clone();
                }
                // The borrow ends before invoking application ShapeBorder methods.
                let ClipShape::Path(path) = clipper.get_clip(size) else {
                    unreachable!("ShapeBorderClipper always returns a path")
                };
                *cache.borrow_mut() = Some((size, path.clone()));
                path
            }
        }
    }

    fn reclips_from(&self, old: &Self) -> bool {
        match (self, old) {
            (Self::Custom(a), Self::Custom(b)) => a.reclips_from(b),
            _ => self != old,
        }
    }

    fn repaint_source(&self) -> Option<incular_core::reactivity::DependencySource> {
        self.reclip().map(|signal| signal.source())
    }
}

impl PartialEq for PhysicalPath {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Fixed(a), Self::Fixed(b)) => a == b,
            (Self::Custom(a), Self::Custom(b)) => Rc::ptr_eq(&a.cache, &b.cache),
            (Self::Shape { clipper: a, .. }, Self::Shape { clipper: b, .. }) => !a.should_reclip(b),
            _ => false,
        }
    }
}

impl CustomClipper for PhysicalPath {
    fn get_clip(&self, size: Size) -> ClipShape {
        ClipShape::Path(self.get(size))
    }

    fn should_reclip(&self, old: &Self) -> bool {
        self.reclips_from(old)
    }

    fn get_approximate_clip_rect(&self, size: Size) -> Rect {
        match self {
            Self::Custom(path) => path.delegate.approximate_clip_rect(size),
            _ => Rect::from_origin_size(Offset::ZERO, size),
        }
    }

    fn reclip(&self) -> Option<ClipReclip> {
        match self {
            Self::Custom(path) => path.delegate.reclip_signal().cloned(),
            _ => None,
        }
    }
}

/// A physical layer with a filled outline, an optional shadow, and a child.
///
/// Pass a [`Path`] for absolute local geometry or a [`ShapeBorderClipper`]
/// to recompute that geometry when the child changes size. The default
/// [`Clip::None`] does not clip the child's paint, but the outline still
/// limits hits.
///
/// ```
/// use std::rc::Rc;
/// use incular_widgets::{
///     BorderSide, CircleBorder, Color, PhysicalShape, ShapeBorderClipper, SizedBox,
/// };
///
/// let clipper = ShapeBorderClipper::new(Rc::new(CircleBorder::new(BorderSide::NONE)), None);
/// let surface = PhysicalShape::new(clipper, Color::WHITE, SizedBox::expand()).elevation(2.);
/// ```
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct PhysicalShape {
    #[builder(setter(into))]
    clipper: PhysicalShapeClipper,
    color: Color,
    #[builder(default = Color::BLACK)]
    shadow_color: Color,
    #[builder(
        default = 0.0,
        setter(transform = |elevation: f32| elevation.max(0.0))
    )]
    pub(super) elevation: f32,
    /// Flutter `clipBehavior`, default `Clip::None`: the child is clipped to
    /// the path only when this is set.
    #[builder(default = Clip::None)]
    clip_behavior: Clip,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl PhysicalShape {
    #[must_use]
    pub fn new(
        clipper: impl Into<PhysicalShapeClipper>,
        color: Color,
        child: impl Into<Widget>,
    ) -> Self {
        Self {
            clipper: clipper.into(),
            color,
            shadow_color: Color::BLACK,
            elevation: 0.0,
            clip_behavior: Clip::None,
            child: Some(child.into()),
        }
    }

    /// Creates a physical shape using a live custom clipper.
    #[must_use]
    pub fn from_custom_clipper(
        clipper: impl CustomClipper,
        color: Color,
        child: impl Into<Widget>,
    ) -> Self {
        Self::new(ClipDelegate::new(clipper), color, child)
    }

    /// Replaces the outline with a custom clipper. Its reclip signal refreshes
    /// paint and hit testing without rebuilding the child.
    #[must_use]
    pub fn custom_clipper(mut self, clipper: impl CustomClipper) -> Self {
        self.clipper = PhysicalShapeClipper::Custom(ClipDelegate::new(clipper));
        self
    }

    /// The configured outline, before resolving it to the child's size.
    #[must_use]
    pub fn clipper(&self) -> &PhysicalShapeClipper {
        &self.clipper
    }

    #[must_use]
    pub fn shadow_color(mut self, color: Color) -> Self {
        self.shadow_color = color;
        self
    }

    #[must_use]
    pub fn elevation(mut self, elevation: f32) -> Self {
        self.elevation = elevation.max(0.0);
        self
    }

    #[must_use]
    pub fn clip_behavior(mut self, clip: Clip) -> Self {
        self.clip_behavior = clip;
        self
    }
}

impl From<PhysicalShape> for Widget {
    /// Flutter `RenderPhysicalShape.paint`: the elevation shadow and the
    /// filled path paint behind the child, which is clipped to the path only
    /// when `clip_behavior` is set. The fill is a layer sized to the child, as
    /// the decoration painter sizes its layers.
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: PhysicalShape) -> Self {
        let PhysicalShape {
            clipper,
            color,
            shadow_color,
            elevation,
            clip_behavior,
            child,
        } = value;
        let Some(child) = child else {
            return childless_physical_surface();
        };
        // The custom outline always restricts hit testing, even when it
        // does not clip painted descendants. Keep the same mounted child
        // when only the paint mode changes.
        let inside = clip_behavior == Clip::AntiAliasWithSaveLayer;
        let fill_inside = if inside { color } else { Color::TRANSPARENT };
        let outline = PhysicalPath::new(clipper);
        let child = physical_fill_in_clip(fill_inside, Some(outline.clone()), child);
        let child: Widget = match &outline {
            PhysicalPath::Fixed(path) => ClipPath::new(path.clone(), child)
                .clip_behavior(clip_behavior)
                .into(),
            PhysicalPath::Shape { .. } | PhysicalPath::Custom(_) => ClipPath::builder()
                .clip_behavior(clip_behavior)
                .child(child)
                .build()
                .custom_clipper(outline.clone())
                .into(),
        };
        // The outline, not the child's painted content, casts both masks.
        let surface = |color| {
            CustomPaint::from_painter(
                Size::ZERO,
                PhysicalPathSurface {
                    path: outline.clone(),
                    color,
                },
            )
            .into()
        };
        let fill = physical_elevation_background(
            elevation,
            shadow_color,
            || surface(Color::WHITE),
            surface(if inside { Color::TRANSPARENT } else { color }),
            PhysicalShadowOutline::Path(outline.clone()),
        );
        Stack::new([Positioned::fill(fill).into(), child])
            .fit(StackFit::Passthrough)
            .clip_behavior(Clip::None)
            .into()
    }
}

fn childless_physical_surface() -> Widget {
    // Retain the same root and use only its sizing slot. A childless render
    // proxy takes the minimum allowed size without a fill, clip, or shadow.
    Stack::new([Widget::from(crate::SizedBox::shrink())])
        .fit(StackFit::Passthrough)
        .clip_behavior(Clip::None)
        .into()
}

fn physical_fill_in_clip(color: Color, outline: Option<PhysicalPath>, child: Widget) -> Widget {
    CustomPaint::from_painter(Size::ZERO, PhysicalGroupFill { color, outline })
        .child(child)
        .into()
}

/// The save layer owns rejection/coverage at its edge. Its backing
/// must paint a solid field rather than another antialiased silhouette.
#[derive(Clone, PartialEq)]
struct PhysicalGroupFill {
    color: Color,
    outline: Option<PhysicalPath>,
}

impl CustomPainter for PhysicalGroupFill {
    fn paint(&self, size: Size) -> DisplayList {
        let mut list = DisplayList::new();
        if self.color.alpha == 0 {
            return list;
        }
        let bounds = self
            .outline
            .as_ref()
            .and_then(|outline| outline.get(size).tight_bounds())
            .unwrap_or(Rect::from_origin_size(Offset::ZERO, size));
        if bounds.size.width > 0. && bounds.size.height > 0. {
            list.push(if self.outline.is_some() {
                PaintCommand::ClipBacking {
                    bounds,
                    color: self.color,
                }
            } else {
                PaintCommand::HardEdgeRect {
                    rect: bounds,
                    color: self.color,
                }
            });
        }
        list
    }

    fn should_repaint(&self, old: &Self) -> bool {
        let reclip = match (&self.outline, &old.outline) {
            (Some(next), Some(previous)) => next.reclips_from(previous),
            _ => self.outline != old.outline,
        };
        reclip || self.color != old.color
    }

    fn repaint_source(&self) -> Option<incular_core::reactivity::DependencySource> {
        if self.color.alpha == 0 {
            return None;
        }
        self.outline.as_ref()?.repaint_source()
    }

    fn hit_test(&self, _: Offset) -> Option<bool> {
        Some(false)
    }
}

#[derive(Clone, PartialEq)]
struct PhysicalPathSurface {
    path: PhysicalPath,
    color: Color,
}

impl CustomPainter for PhysicalPathSurface {
    fn paint(&self, size: Size) -> DisplayList {
        if self.color.alpha == 0 {
            return DisplayList::default();
        }
        let mut canvas = Canvas::default();
        canvas.fill_path(self.path.get(size), self.color, FillRule::NonZero);
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self.path.reclips_from(&old.path) || self.color != old.color
    }

    fn repaint_source(&self) -> Option<incular_core::reactivity::DependencySource> {
        if self.color.alpha == 0 {
            return None;
        }
        self.path.repaint_source()
    }

    fn hit_test(&self, _: Offset) -> Option<bool> {
        Some(false)
    }
}

/// Draws a foreground engineering grid without intercepting pointer hits.
///
/// An interval must be finite and positive and both division counts must
/// be nonzero. Invalid parameters or grids requiring more than 16,384
/// lines leave the content visible without a grid.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct GridPaper {
    #[builder(default = Color::rgba(195, 232, 243, 127))]
    color: Color,
    #[builder(default = 100.0)]
    interval: f32,
    #[builder(default = 2)]
    divisions: usize,
    #[builder(default = 5)]
    subdivisions: usize,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl Default for GridPaper {
    fn default() -> Self {
        Self::new()
    }
}

impl GridPaper {
    #[must_use]
    pub fn new() -> Self {
        Self {
            color: Color::rgba(195, 232, 243, 127),
            interval: 100.0,
            divisions: 2,
            subdivisions: 5,
            child: None,
        }
    }

    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    #[must_use]
    pub fn interval(mut self, interval: f32) -> Self {
        self.interval = interval;
        self
    }

    /// Sets the positive number of divisions per interval.
    #[must_use]
    pub fn divisions(mut self, divisions: usize) -> Self {
        self.divisions = divisions;
        self
    }

    /// Sets the positive number of subdivisions.
    #[must_use]
    pub fn subdivisions(mut self, subdivisions: usize) -> Self {
        self.subdivisions = subdivisions;
        self
    }

    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct GridPaperPainter {
    color: Color,
    interval: f32,
    divisions: usize,
    subdivisions: usize,
}

impl CustomPainter for GridPaperPainter {
    fn paint(&self, size: Size) -> DisplayList {
        const MAX_GRID_LINES: u32 = 16_384;
        let interval = f64::from(self.interval);
        if !interval.is_finite() || interval <= 0. || self.divisions == 0 || self.subdivisions == 0
        {
            return DisplayList::default();
        }
        let step = interval / (self.divisions as f64 * self.subdivisions as f64);
        let medium = interval / self.subdivisions as f64;
        let estimated_lines =
            (f64::from(size.width) / step).floor() + (f64::from(size.height) / step).floor() + 2.;
        if estimated_lines > f64::from(MAX_GRID_LINES) {
            return DisplayList::default();
        }
        let mut canvas = Canvas::default();
        let mut remaining = MAX_GRID_LINES;
        for (extent, vertical) in [(size.width, true), (size.height, false)] {
            let mut coordinate = 0.;
            while coordinate <= f64::from(extent) {
                // Guard the actual count as well: accumulated rounding can
                // place one more stroke on the final edge than division predicts.
                if remaining == 0 {
                    return DisplayList::default();
                }
                remaining -= 1;
                let width = if coordinate % interval == 0. {
                    1.
                } else if coordinate % medium == 0. {
                    0.5
                } else {
                    0.25
                };
                // Accumulate in double precision as Flutter does; only the
                // final points use the renderer-neutral logical pixel type.
                let position = coordinate as f32;
                let (start, end) = if vertical {
                    (
                        Offset::new(position, 0.),
                        Offset::new(position, size.height),
                    )
                } else {
                    (Offset::new(0., position), Offset::new(size.width, position))
                };
                let mut path = Path::builder();
                path.move_to(start).line_to(end);
                canvas.stroke_path(
                    Arc::new(path.build()),
                    self.color,
                    Stroke {
                        width,
                        ..Stroke::default()
                    },
                );
                coordinate += step;
            }
        }
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }

    fn hit_test(&self, _: Offset) -> Option<bool> {
        Some(false)
    }
}

impl From<GridPaper> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: GridPaper) -> Self {
        let paint = CustomPaint::new(Size::ZERO, DisplayList::default()).foreground_painter(
            GridPaperPainter {
                color: value.color,
                interval: value.interval,
                divisions: value.divisions,
                subdivisions: value.subdivisions,
            },
        );
        if let Some(child) = value.child {
            paint.child(child).into()
        } else {
            paint.into()
        }
    }
}
