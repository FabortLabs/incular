//! Transforming layout primitives.

use typed_builder::TypedBuilder;

use crate::tree::ChildLayoutMode;
use crate::{Widget, WidgetKind};

/// Rotates its child by an integral number of quarter turns (90 degrees each).
///
/// As Flutter's `RenderRotatedBox`, odd quarter turns swap the reported
/// dimensions: the child is laid out with flipped constraints and the box is
/// its transposed size, with the child centered. The rotation itself applies
/// about the child's center, observed by paint, hit testing, and semantics.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct RotatedBox {
    quarter_turns: i32,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl RotatedBox {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(quarter_turns: i32, child: impl Into<Widget>) -> Self {
        Self {
            quarter_turns,
            child: Some(child.into()),
        }
    }

    /// An empty rotated box, with zero intrinsics and no paint child.
    #[must_use]
    pub const fn without_child(quarter_turns: i32) -> Self {
        Self {
            quarter_turns,
            child: None,
        }
    }
}

impl From<RotatedBox> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: RotatedBox) -> Self {
        let radians = value.quarter_turns.rem_euclid(4) as f32 * std::f32::consts::FRAC_PI_2;
        let rotated = value
            .child
            .map(|child| crate::Transform::rotation(radians, child).into());
        Widget::from_kind(WidgetKind::ProxyLayout {
            mode: ChildLayoutMode::QuarterTurns(value.quarter_turns),
            child: rotated,
        })
    }
}

/// Translates its child by a fraction of the child's size.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct FractionalTranslation {
    translation: incular_core::Offset,
    #[builder(default = true)]
    transform_hit_tests: bool,
    #[builder(setter(into))]
    child: Widget,
}

impl FractionalTranslation {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(translation: incular_core::Offset, child: impl Into<Widget>) -> Self {
        Self {
            translation,
            transform_hit_tests: true,
            child: child.into(),
        }
    }

    #[must_use]
    pub fn transform_hit_tests(mut self, transform: bool) -> Self {
        self.transform_hit_tests = transform;
        self
    }
}

impl From<FractionalTranslation> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: FractionalTranslation) -> Self {
        Widget::fractional_translation(value.translation, value.transform_hit_tests, value.child)
    }
}
