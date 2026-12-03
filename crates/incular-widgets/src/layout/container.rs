//! Flutter-style Container composition widget.
//!
//! [`Container`] is a convenience composition widget that combines common
//! painting, positioning, sizing, padding, margins, and transforms into a single
//! ergonomic descriptor. It lowers to existing primitive widgets without introducing
//! a duplicate layout or rendering engine.

use std::rc::Rc;

use incular_config::{Alignment, Clip, Constraints, EdgeInsets, EdgeInsetsGeometry, TextDirection};
use incular_core::{Color, Transform as CoreTransform};
use incular_rendering::{Border, Brush, CornerRadii};
use smart_default::SmartDefault;
use typed_builder::TypedBuilder;

use crate::layout::ClipDelegate;
use crate::layout::basic::{
    Align, ClipPath, ClipRRect, ClipRect, ConstrainedBox, FractionallySizedBox, Padding, SizedBox,
};
use crate::{
    AlignmentGeometry, Decoration, DecorationPosition, ShapeBorderClipper, Transform, Widget,
};

/// A convenience composition widget combining sizing, constraints, margin,
/// padding, background color/decoration, alignment, transforms, and clipping.
///
/// Like Flutter's `Container`, it does not clip unless
/// [`Container::clip_behavior`] opts in: an implicit clip would add a clip
/// widget, compositor layers and (for rounded corners) a stencil mask to
/// every decorated box.
#[derive(Clone, Debug, PartialEq, TypedBuilder, SmartDefault)]
pub struct Container {
    #[builder(default, setter(strip_option, into))]
    pub child: Option<Widget>,
    #[builder(default, setter(strip_option))]
    pub alignment: Option<Alignment>,
    #[builder(default, setter(strip_option, into))]
    pub padding: Option<EdgeInsetsGeometry>,
    #[builder(default, setter(strip_option, into))]
    pub margin: Option<EdgeInsetsGeometry>,
    #[builder(default, setter(strip_option))]
    pub color: Option<Color>,
    #[builder(default, setter(strip_option, into))]
    pub background: Option<Brush>,
    #[builder(default, setter(strip_option, into))]
    pub border: Option<Border>,
    #[builder(default, setter(into))]
    pub radius: CornerRadii,
    #[builder(default, setter(strip_option))]
    pub constraints: Option<Constraints>,
    #[builder(default, setter(strip_option))]
    pub width: Option<f32>,
    #[builder(default, setter(strip_option))]
    pub height: Option<f32>,
    #[builder(default, setter(strip_option))]
    pub transform: Option<CoreTransform>,
    /// Where the transform pivots within the outer box, including its margin.
    /// The default pivot is the top-left corner.
    #[builder(default, setter(strip_option, into))]
    pub transform_alignment: Option<AlignmentGeometry>,
    /// Background decoration, resolved identically for the builder, fluent
    /// API, and struct literals.
    #[builder(default, setter(strip_option, into))]
    pub decoration: Option<Decoration>,
    /// Flutter `Container.foregroundDecoration`: painted in front of the
    /// child.
    #[builder(default, setter(strip_option, into))]
    pub foreground_decoration: Option<Decoration>,
    #[default(Clip::None)]
    #[builder(default = Clip::None)]
    pub clip_behavior: Clip,
}

impl Container {
    /// Creates a new empty Container.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a new Container wrapping a child widget.
    #[must_use]
    pub fn with_child(child: impl Into<Widget>) -> Self {
        Self {
            child: Some(child.into()),
            ..Self::default()
        }
    }

    /// Creates an empty Container.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Sets the child widget.
    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    /// Sets inner alignment of the child within container bounds.
    #[must_use]
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = Some(alignment);
        self
    }

    /// Sets inner padding.
    #[must_use]
    pub fn padding(mut self, padding: impl Into<EdgeInsetsGeometry>) -> Self {
        self.padding = Some(padding.into());
        self
    }

    /// Sets outer margin.
    #[must_use]
    pub fn margin(mut self, margin: impl Into<EdgeInsetsGeometry>) -> Self {
        self.margin = Some(margin.into());
        self
    }

    /// Sets background solid color.
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Sets background brush (color, gradient, etc.).
    #[must_use]
    pub fn background(mut self, brush: impl Into<Brush>) -> Self {
        self.background = Some(brush.into());
        self
    }

    /// Sets container border.
    #[must_use]
    pub fn border(mut self, border: impl Into<Border>) -> Self {
        self.border = Some(border.into());
        self
    }

    /// Sets the box, shape, or logo decoration behind the content.
    #[must_use]
    pub fn decoration(mut self, decoration: impl Into<Decoration>) -> Self {
        self.decoration = Some(decoration.into());
        self
    }

    /// Flutter `Container.foregroundDecoration`: a decoration painted in
    /// front of the child.
    #[must_use]
    pub fn foreground_decoration(mut self, decoration: impl Into<Decoration>) -> Self {
        self.foreground_decoration = Some(decoration.into());
        self
    }

    /// Sets container corner radii.
    #[must_use]
    pub fn radius(mut self, radius: impl Into<CornerRadii>) -> Self {
        self.radius = radius.into();
        self
    }

    /// Sets explicit fixed width.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Sets explicit fixed height.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// Sets additional layout constraints.
    #[must_use]
    pub fn constraints(mut self, constraints: Constraints) -> Self {
        self.constraints = Some(constraints);
        self
    }

    /// Sets transform matrix applied to the container.
    #[must_use]
    pub fn transform(mut self, transform: CoreTransform) -> Self {
        self.transform = Some(transform);
        self
    }

    /// Sets the physical or direction-relative pivot of the transform.
    #[must_use]
    pub fn transform_alignment(mut self, alignment: impl Into<AlignmentGeometry>) -> Self {
        self.transform_alignment = Some(alignment.into());
        self
    }

    /// Sets clipping behavior.
    #[must_use]
    pub fn clip_behavior(mut self, clip: Clip) -> Self {
        self.clip_behavior = clip;
        self
    }
}

impl From<Container> for Widget {
    fn from(value: Container) -> Self {
        if let Some(requirement) = value
            .decoration
            .as_ref()
            .and_then(|decoration| match decoration {
                // The paint object, clip, and Padding resolve ordinary
                // logical geometry in place. Custom border dimensions can
                // still require a scope-specific decoration before lowering.
                Decoration::Box(box_) if box_.custom_border.is_some() => {
                    box_.direction_requirement(true)
                }
                _ => None,
            })
        {
            return Widget::from(
                crate::Builder::new(move |context| {
                    let direction = context
                        .text_direction()
                        .expect("validated directional Container");
                    Container::build_widget(value.clone(), Some(direction))
                })
                .require_directionality(requirement),
            )
            .with_container_diagnostic_identity();
        }
        Container::build_widget(value, None).with_container_diagnostic_identity()
    }
}

// A logical zero still requires Directionality.
fn needs_padding(padding: EdgeInsetsGeometry) -> bool {
    !matches!(padding, EdgeInsetsGeometry::Physical(value) if value.is_zero())
}

impl Container {
    fn build_widget(mut value: Self, direction: Option<incular_config::TextDirection>) -> Widget {
        let original_child = value.child.clone();
        // Layout and child clipping need physical radii, but a full painter
        // keeps the original logical decoration as its cache identity.
        let logical_paint = if let (Some(direction), Some(Decoration::Box(box_))) =
            (direction, value.decoration.as_mut())
        {
            let source = box_.clone();
            *box_ = source.clone().resolved_for_direction(direction);
            (source.has_aligned_gradient() || source.directional_border.is_some()).then_some(source)
        } else {
            None
        };
        let non_negative = |value: Option<f32>| value.map(|value| value.max(0.0));
        let constraints = value.constraints.map(|constraints| {
            constraints.tighten(non_negative(value.width), non_negative(value.height))
        });
        let tightly_sized = constraints.map_or_else(
            || value.width.is_some() && value.height.is_some(),
            |bounds| {
                bounds.min_width() == bounds.max_width()
                    && bounds.min_height() == bounds.max_height()
            },
        );
        let mut current = match value.child {
            None if !tightly_sized => {
                // Flutter uses LimitedBox(0, 0) around an expanding child.
                // A childless one-to-one fill takes the finite maxima or
                // the incoming minima on unbounded axes without a dummy leaf.
                FractionallySizedBox::empty()
                    .width_factor(1.0)
                    .height_factor(1.0)
                    .into()
            }
            child => {
                let child = child.unwrap_or_else(|| SizedBox::shrink().into());
                match value.alignment {
                    Some(alignment) => Align::new(alignment, child).into(),
                    None => child,
                }
            }
        };

        let decoration = value.decoration.as_ref();
        let box_decoration = decoration.and_then(|decoration| match decoration {
            Decoration::Box(box_) => Some(box_),
            Decoration::Shape(_) | Decoration::Logo(_) => None,
        });
        let border = value.border.or_else(|| {
            box_decoration
                .and_then(|decoration| decoration.border)
                .filter(|border| border.top.style != crate::BorderStyle::None)
                .map(Into::into)
        });
        let radius = if value.radius.is_zero() {
            box_decoration
                .and_then(|decoration| decoration.border_radius)
                .map_or(value.radius, Into::into)
        } else {
            value.radius
        };

        // Padding is independent of painting. A decoration border can have
        // an inset even when its style is invisible.
        // A ShapeDecoration can provide directional insets and a
        // direction-sensitive clip path. Resolve both from the same scope.
        if let Some(Decoration::Shape(shape)) = decoration
            && value.clip_behavior == Clip::None
        {
            let effective_padding =
                value.padding.unwrap_or(EdgeInsetsGeometry::ZERO) + shape.shape.dimensions_geometry();
            if needs_padding(effective_padding) {
                current = Padding::new(effective_padding, current).into();
            }
        } else if let Some(Decoration::Shape(shape)) = decoration {
            let shape = shape.shape.clone();
            let padding = value.padding.unwrap_or(EdgeInsetsGeometry::ZERO);
            let clip = value.clip_behavior;
            current = crate::Builder::new(move |context| {
                let direction = context.text_direction();
                let dimensions = shape
                    .dimensions_geometry()
                    .resolve(direction.unwrap_or(TextDirection::Ltr));
                let inset = padding + EdgeInsetsGeometry::from(dimensions);
                let child = if needs_padding(inset) {
                    Padding::new(inset, current.clone()).into()
                } else {
                    current.clone()
                };
                if clip == Clip::None {
                    child
                } else {
                    ClipPath::builder()
                        .child(child)
                        .clip_behavior(clip)
                        .clipper(ClipDelegate::new(ShapeBorderClipper::new(
                            shape.clone(),
                            direction,
                        )))
                        .build()
                        .into()
                }
            })
            .into();
        } else {
            let border_padding = match decoration {
                Some(Decoration::Box(box_)) => {
                    box_.padding().map_or(EdgeInsetsGeometry::ZERO, |insets| {
                        direction.map_or(insets, |direction| insets.resolve(direction).into())
                    })
                }
                None => value.border.map_or(EdgeInsetsGeometry::ZERO, |border| {
                    EdgeInsets::all(border.width).into()
                }),
                _ => EdgeInsetsGeometry::ZERO,
            };
            let effective_padding =
                value.padding.unwrap_or(EdgeInsetsGeometry::ZERO) + border_padding;
            if needs_padding(effective_padding) {
                current = Padding::new(effective_padding, current).into();
            }
            // Clip only the child, not a decoration's shadow or outside stroke.
            if value.clip_behavior != Clip::None {
                current = match decoration {
                    Some(Decoration::Box(box_)) => box_.clip_child(value.clip_behavior, current),
                    Some(Decoration::Logo(_)) => ClipRect::new(current)
                        .clip_behavior(value.clip_behavior)
                        .into(),
                    _ => current,
                };
            }
        }
        let standalone_clip = value.clip_behavior != Clip::None && decoration.is_none();

        // 3. Decoration, then the optional foreground over it. Keep the
        // single render object for simple boxes.
        let background = value
            .color
            .map(Brush::Solid)
            .or(value.background)
            .or_else(|| {
                box_decoration.and_then(|box_| {
                    box_.gradient
                        .clone()
                        .or_else(|| box_.color.map(Brush::Solid))
                })
            });
        match value.decoration {
            Some(Decoration::Box(box_))
                if box_.needs_full_painter()
                    || logical_paint
                        .as_ref()
                        .is_some_and(|source| source.directional_border.is_some()) =>
            {
                // Use the same retained content slot as the foreground
                // painter, so changing paint order cannot replace the child.
                current = crate::painting_effects::decorated_box(
                    logical_paint.unwrap_or(box_),
                    DecorationPosition::Background,
                    None,
                    Some(current),
                )
                .as_container_background(false);
            }
            Some(Decoration::Box(box_)) => {
                let resolve_directional_radius =
                    value.radius.is_zero() && box_.directional_border_radius.is_some();
                current = Widget::decorated_with_hit(
                    None,
                    background,
                    border,
                    radius,
                    Some(current),
                    Some(Rc::new(box_)),
                )
                .as_container_background(resolve_directional_radius);
            }
            Some(decoration) => {
                current = decoration.decorate(current, DecorationPosition::Background);
            }
            None if background.is_some() || border.is_some() || !radius.is_zero() => {
                current =
                    Widget::decorated_with_hit(None, background, border, radius, Some(current), None);
            }
            None => {}
        }
        if let Some(foreground) = value.foreground_decoration {
            current = foreground.decorate(current, DecorationPosition::Foreground);
        }

        // 4. Sizing / Constraints, as Flutter's `Container` builds them:
        // `constraints.tighten(width, height)` when both are given, which
        // clamps the dimensions into the constraints, otherwise
        // `BoxConstraints.tightFor(width, height)`. An infinite dimension
        // (`width: double.infinity`) fills the parent's maximum, which is
        // what `SizedBox` does with it.
        match (constraints, value.width, value.height) {
            (Some(constraints), _, _) => {
                if constraints != Constraints::unbounded() {
                    current = ConstrainedBox::new(constraints, current).into();
                }
            }
            (None, None, None) => {}
            (None, width, height) => {
                current = SizedBox::from_dimensions(width, height, Some(current)).into();
            }
        }

        // 5. Margin (outer padding)
        if let Some(margin) = value.margin
            && needs_padding(margin)
        {
            current = Padding::new(margin, current).into();
        }

        // 6. Transform
        if let Some(transform) = value.transform {
            let transformed = Transform::new(transform, current);
            current = match value.transform_alignment {
                Some(alignment) => transformed.alignment(alignment).into(),
                None => transformed.into(),
            };
        }

        // The Incular-only shorthand without a BoxDecoration remains an
        // outer rectangle/rounded-rectangle clip.
        if standalone_clip {
            current = if radius.is_zero() {
                ClipRect::new(current)
                    .clip_behavior(value.clip_behavior)
                    .into()
            } else {
                ClipRRect::new(radius, current)
                    .clip_behavior(value.clip_behavior)
                    .into()
            };
        }

        if original_child.is_some_and(|child| child.ptr_eq(&current)) {
            // A no-op Container still owns its identity. Otherwise keying
            // it would rename its child, and giving or removing a child key
            // could replace the mounted Container.
            Widget::with_separate_identity(current)
        } else {
            current
        }
    }
}
