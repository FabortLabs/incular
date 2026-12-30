//! Geometry for positioning a child window relative to its parent and work area.

use incular_core::{Offset, Rect, Size};

/// Where a window goes relative to its parent when it is first shown or
/// when the parent moves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowPlacement {
    /// The rectangle the window attaches to, in the parent's logical client
    /// coordinates. `None` is the parent's whole frame, decorations
    /// included.
    pub anchor: Option<Rect>,
    pub positioner: WindowPositioner,
    /// Whether the window may go outside its parent. Otherwise the point it
    /// attaches to stays within the parent, as in Flutter.
    pub detached: bool,
}

impl WindowPlacement {
    /// Attaches a window to `anchor` in the parent's logical coordinates.
    #[must_use]
    pub const fn at(anchor: Rect, positioner: WindowPositioner) -> Self {
        Self {
            anchor: Some(anchor),
            positioner,
            detached: false,
        }
    }

    /// Attaches a window to the parent's whole frame.
    #[must_use]
    pub const fn beside_parent(positioner: WindowPositioner) -> Self {
        Self {
            anchor: None,
            positioner,
            detached: false,
        }
    }

    /// Puts the top-left corner of the window's frame at a point in the
    /// parent's logical client coordinates. The point may lie outside the
    /// parent, on any display. The window slides to stay on that display;
    /// if no display holds the point any more, it slides to the parent's.
    #[must_use]
    pub const fn at_point(origin: Offset) -> Self {
        Self {
            anchor: Some(Rect {
                origin,
                size: Size::ZERO,
            }),
            positioner: WindowPositioner {
                parent_anchor: WindowPositionerAnchor::TopLeft,
                child_anchor: WindowPositionerAnchor::TopLeft,
                offset: Offset::ZERO,
                constraint_adjustment: WindowPositionerConstraintAdjustment {
                    flip_x: false,
                    flip_y: false,
                    slide_x: true,
                    slide_y: true,
                    resize_x: false,
                    resize_y: false,
                },
            },
            detached: true,
        }
    }

    pub(crate) fn is_valid(&self) -> bool {
        let offset = self.positioner.offset;
        offset.x.is_finite()
            && offset.y.is_finite()
            && self.anchor.is_none_or(|anchor| axes(anchor).is_some())
    }
}

/// A corner, edge midpoint, or center of a window or anchor rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowPositionerAnchor {
    #[default]
    Center,
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    BottomLeft,
    TopRight,
    BottomRight,
}

impl WindowPositionerAnchor {
    const fn fractions(self) -> [f64; 2] {
        match self {
            Self::Center => [0.5, 0.5],
            Self::Top => [0.5, 0.],
            Self::Bottom => [0.5, 1.],
            Self::Left => [0., 0.5],
            Self::Right => [1., 0.5],
            Self::TopLeft => [0., 0.],
            Self::BottomLeft => [0., 1.],
            Self::TopRight => [1., 0.],
            Self::BottomRight => [1., 1.],
        }
    }
}

/// Which work-area adjustments the host is allowed to apply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowPositionerConstraintAdjustment {
    pub flip_x: bool,
    pub flip_y: bool,
    pub slide_x: bool,
    pub slide_y: bool,
    pub resize_x: bool,
    pub resize_y: bool,
}

/// Computes a child window's placement in a single physical coordinate
/// space. The point formed by the parent's anchor plus the offset is
/// clamped to the parent before the child's anchor is aligned to it.
///
/// The ordered candidates are unadjusted, horizontal flip, vertical
/// flip, both flips, sliding, and resizing. Only a fully contained
/// candidate wins. If none fits, the original placement is retained.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowPositioner {
    pub parent_anchor: WindowPositionerAnchor,
    pub child_anchor: WindowPositionerAnchor,
    pub offset: Offset,
    pub constraint_adjustment: WindowPositionerConstraintAdjustment,
}

impl WindowPositioner {
    #[must_use]
    pub const fn parent_anchor(mut self, anchor: WindowPositionerAnchor) -> Self {
        self.parent_anchor = anchor;
        self
    }

    #[must_use]
    pub const fn child_anchor(mut self, anchor: WindowPositionerAnchor) -> Self {
        self.child_anchor = anchor;
        self
    }

    #[must_use]
    pub const fn offset(mut self, offset: Offset) -> Self {
        self.offset = offset;
        self
    }

    #[must_use]
    pub const fn constraint_adjustment(
        mut self,
        adjustment: WindowPositionerConstraintAdjustment,
    ) -> Self {
        self.constraint_adjustment = adjustment;
        self
    }

    /// Places the child using the supplied parent and display rectangles.
    /// All inputs must be finite and representable in one coordinate space.
    ///
    /// # Panics
    /// Panics on invalid geometry. A host handling incomplete geometry
    /// can use the checked version instead.
    #[must_use]
    pub fn place_window(
        self,
        child_size: Size,
        anchor_rect: Rect,
        parent_rect: Rect,
        display_rect: Rect,
    ) -> Rect {
        self.try_place_window(child_size, anchor_rect, parent_rect, display_rect)
            .expect("window placement requires finite, non-negative geometry")
    }

    /// Accepts zero extents, but rejects non-finite rectangles, extents or
    /// offsets, and results that the retained geometry cannot represent.
    #[must_use]
    pub fn try_place_window(
        self,
        child_size: Size,
        anchor_rect: Rect,
        parent_rect: Rect,
        display_rect: Rect,
    ) -> Option<Rect> {
        Size::maybe_new(child_size.width, child_size.height)?;
        let lengths = [f64::from(child_size.width), f64::from(child_size.height)];
        let anchor = axes(anchor_rect)?;
        let parent = axes(parent_rect)?;
        let display = axes(display_rect)?;
        let parent_fractions = self.parent_anchor.fractions();
        let child_fractions = self.child_anchor.fractions();
        let offsets = [f64::from(self.offset.x), f64::from(self.offset.y)];
        if offsets.iter().any(|offset| !offset.is_finite()) {
            return None;
        }

        let align = |flip: [bool; 2]| -> [Axis; 2] {
            std::array::from_fn(|i| {
                let (parent_fraction, child_fraction, delta) = if flip[i] {
                    (
                        1. - parent_fractions[i],
                        1. - child_fractions[i],
                        -offsets[i],
                    )
                } else {
                    (parent_fractions[i], child_fractions[i], offsets[i])
                };
                let origin = parent[i].clamp(anchor[i].point(parent_fraction) + delta)
                    - lengths[i] * child_fraction;
                Axis::new(origin, lengths[i])
            })
        };
        let inside = |candidate: [Axis; 2]| {
            display[0].covers(candidate[0]) && display[1].covers(candidate[1])
        };
        let original = align([false, false]);
        if inside(original) {
            return rect(original);
        }

        let a = self.constraint_adjustment;
        for (enabled, flip) in [
            (a.flip_x, [true, false]),
            (a.flip_y, [false, true]),
            (a.flip_x && a.flip_y, [true, true]),
        ] {
            if enabled {
                let candidate = align(flip);
                if inside(candidate) {
                    return rect(candidate);
                }
            }
        }

        let slid = [
            if a.slide_x {
                original[0].slide_into(display[0])
            } else {
                original[0]
            },
            if a.slide_y {
                original[1].slide_into(display[1])
            } else {
                original[1]
            },
        ];
        if inside(slid) {
            return rect(slid);
        }

        let x = if a.resize_x {
            original[0].intersect(display[0])
        } else {
            Some(original[0])
        };
        let y = if a.resize_y {
            original[1].intersect(display[1])
        } else {
            Some(original[1])
        };
        if let (Some(x), Some(y)) = (x, y)
            && inside([x, y])
        {
            return rect([x, y]);
        }
        rect(original)
    }
}

#[derive(Clone, Copy)]
struct Axis {
    low: f64,
    high: f64,
}

impl Axis {
    fn new(low: f64, extent: f64) -> Self {
        Self {
            low,
            high: low + extent,
        }
    }

    fn extent(self) -> f64 {
        self.high - self.low
    }

    fn point(self, fraction: f64) -> f64 {
        self.low + fraction * self.extent()
    }

    fn clamp(self, value: f64) -> f64 {
        value.clamp(self.low, self.high)
    }

    fn covers(self, child: Self) -> bool {
        self.low <= child.low && child.high <= self.high
    }

    fn slide_into(self, container: Self) -> Self {
        let delta = if self.low < container.low {
            container.low - self.low
        } else if self.high > container.high {
            container.high - self.high
        } else {
            0.
        };
        Self {
            low: self.low + delta,
            high: self.high + delta,
        }
    }

    fn intersect(self, container: Self) -> Option<Self> {
        let low = self.low.max(container.low);
        let high = self.high.min(container.high);
        (high >= low).then_some(Self { low, high })
    }
}

fn axes(rect: Rect) -> Option<[Axis; 2]> {
    Size::maybe_new(rect.size.width, rect.size.height)?;
    if !rect.origin.x.is_finite() || !rect.origin.y.is_finite() {
        return None;
    }
    Some([
        Axis::new(f64::from(rect.origin.x), f64::from(rect.size.width)),
        Axis::new(f64::from(rect.origin.y), f64::from(rect.size.height)),
    ])
}

fn rect([x, y]: [Axis; 2]) -> Option<Rect> {
    let origin = Offset::new(x.low as f32, y.low as f32);
    if !origin.x.is_finite() || !origin.y.is_finite() {
        return None;
    }
    Some(Rect::from_origin_size(
        origin,
        Size::maybe_new(x.extent() as f32, y.extent() as f32)?,
    ))
}
