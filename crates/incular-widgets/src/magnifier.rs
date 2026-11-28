//! The renderer-independent parts of Flutter's magnifier
//! (`widgets/magnifier.dart`): the gesture information a text magnifier
//! follows, its configuration and decoration, and the backdrop transform a
//! `RawMagnifier` applies.
//!
//! [`RawMagnifier`] builds Flutter's widget: the backdrop magnified through
//! a matrix [`crate::BackdropFilter`] and clipped to the decoration's shape,
//! under the decoration's shadows and border.

use std::{cell::{Cell, RefCell}, rc::Rc, sync::Arc};

use incular_config::{Alignment, Clip};
use incular_core::{Offset, Rect, Size, Transform};
use incular_rendering::Path;

use crate::{
    BackdropFilter, BoxShadow, ClipPath, DecoratedShapeBox, IgnorePointer, Opacity,
    RoundedRectangleBorder, ShapeBorder, ShapeDecoration, SizedBox, Stack, Widget,
};

/// Flutter's `Rect.largest`, which `_NegativeClip` starts from.
const LARGEST: Rect = Rect {
    origin: Offset::new(-1.0e9, -1.0e9),
    size: Size {
        width: 2.0e9,
        height: 2.0e9,
    },
};

const ZERO_RECT: Rect = Rect {
    origin: Offset::ZERO,
    size: Size::ZERO,
};

/// Flutter `MagnifierInfo`: where the gesture driving a text magnifier is,
/// in global coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MagnifierInfo {
    pub global_gesture_position: Offset,
    /// The bounds of the line the gesture is on.
    pub current_line_boundaries: Rect,
    pub caret_rect: Rect,
    /// The bounds of the text field.
    pub field_bounds: Rect,
}

impl MagnifierInfo {
    /// Flutter `MagnifierInfo.empty`.
    pub const EMPTY: Self = Self {
        global_gesture_position: Offset::ZERO,
        current_line_boundaries: ZERO_RECT,
        caret_rect: ZERO_RECT,
        field_bounds: ZERO_RECT,
    };
}

impl std::fmt::Display for MagnifierInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fn write_rect(f: &mut std::fmt::Formatter<'_>, rect: Rect) -> std::fmt::Result {
            write!(
                f,
                "Rect.fromLTRB({:.1}, {:.1}, {:.1}, {:.1})",
                rect.origin.x,
                rect.origin.y,
                rect.origin.x + rect.size.width,
                rect.origin.y + rect.size.height,
            )
        }

        write!(
            f,
            "MagnifierInfo(position: Offset({:.1}, {:.1}), line: ",
            self.global_gesture_position.x, self.global_gesture_position.y
        )?;
        write_rect(f, self.current_line_boundaries)?;
        f.write_str(", caret: ")?;
        write_rect(f, self.caret_rect)?;
        f.write_str(", field: ")?;
        write_rect(f, self.field_bounds)?;
        f.write_str(")")
    }
}

/// Builds a text magnifier for the gesture, or `None` for no magnifier.
pub type MagnifierBuilder = Rc<dyn Fn(MagnifierInfo) -> Option<Widget>>;

/// Flutter `TextMagnifierConfiguration`.
#[derive(Clone)]
pub struct TextMagnifierConfiguration {
    magnifier_builder: Option<MagnifierBuilder>,
    should_display_handles_in_magnifier: bool,
}

impl PartialEq for TextMagnifierConfiguration {
    fn eq(&self, other: &Self) -> bool {
        self.should_display_handles_in_magnifier == other.should_display_handles_in_magnifier
            && match (&self.magnifier_builder, &other.magnifier_builder) {
                (None, None) => true,
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                _ => false,
            }
    }
}

impl Default for TextMagnifierConfiguration {
    fn default() -> Self {
        Self::disabled()
    }
}

impl TextMagnifierConfiguration {
    /// Flutter `TextMagnifierConfiguration.disabled`: builds no magnifier
    /// and shows handles in it.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            magnifier_builder: None,
            should_display_handles_in_magnifier: true,
        }
    }

    #[must_use]
    pub fn new(builder: impl Fn(MagnifierInfo) -> Option<Widget> + 'static) -> Self {
        Self {
            magnifier_builder: Some(Rc::new(builder)),
            ..Self::disabled()
        }
    }

    /// Whether the selection handles show inside the magnifier. Defaults to
    /// true.
    #[must_use]
    pub const fn should_display_handles_in_magnifier(mut self, display: bool) -> Self {
        self.should_display_handles_in_magnifier = display;
        self
    }

    #[must_use]
    pub const fn displays_handles_in_magnifier(&self) -> bool {
        self.should_display_handles_in_magnifier
    }

    /// The magnifier for `info`; `None` without a builder.
    #[must_use]
    pub fn build(&self, info: MagnifierInfo) -> Option<Widget> {
        self.magnifier_builder
            .as_ref()
            .and_then(|builder| builder(info))
    }
}

impl TextMagnifierConfiguration {
    pub(crate) fn has_builder(&self) -> bool {
        self.magnifier_builder.is_some()
    }
}

/// The active magnifier geometry of an editor whose builder is enabled.
#[doc(hidden)]
pub struct TextMagnifierState {
    info: Cell<Option<MagnifierInfo>>,
    revision: RefCell<Rc<Cell<u64>>>,
}

impl crate::tree::RetainedState for TextMagnifierState {
    fn rebind_revision(&self, revision: Rc<Cell<u64>>) {
        self.revision.replace(revision);
    }
}

impl TextMagnifierState {
    pub(crate) fn new(revision: Rc<Cell<u64>>) -> Self {
        Self {
            info: Cell::new(None),
            revision: RefCell::new(revision),
        }
    }

    pub(crate) fn overlay(&self, configuration: &TextMagnifierConfiguration) -> Option<Widget> {
        let info = self.info.get()?;
        configuration.build(info).map(|widget| IgnorePointer::new(widget).into())
    }

    /// Updates the position, or removes the magnifier with `None`.
    pub fn set_info(&self, info: Option<MagnifierInfo>) -> bool {
        if self.info.replace(info) == info {
            return false;
        }
        let revision = self.revision.borrow();
        revision.set(revision.get().wrapping_add(1));
        true
    }
}

pub(crate) fn with_text_magnifier(
    child: impl Fn(Rc<TextMagnifierState>) -> Widget + 'static,
    configuration: TextMagnifierConfiguration,
) -> Widget {
    use crate::{OverlayPortal, Positioned, StackFit, TransientRole};

    Widget::retained_builder(
        TextMagnifierState::new,
        move |state, _, _| {
            let overlay = state.overlay(&configuration);
            let mut portal = OverlayPortal::new(SizedBox::shrink())
                .role(TransientRole::Tooltip)
                .show(overlay.is_some());
            if let Some(overlay) = overlay {
                portal = portal.overlay_child_layout_builder(move |_, _| overlay.clone());
            }
            Stack::new([
                child(state.clone()),
                Positioned::new(portal).left(0.).top(0.).width(0.).height(0.).into(),
            ])
            .fit(StackFit::Passthrough)
            .clip_behavior(Clip::None)
            .into()
        },
        false,
    )
}

type MagnifierOverlayBuilder = Rc<dyn for<'a> Fn(&crate::BuildContext<'a>) -> Widget>;

#[derive(Default)]
struct MagnifierControllerState {
    overlay: RefCell<Option<MagnifierOverlayBuilder>>,
    animation: Option<incular_animation::AnimationController>,
    revision: Rc<Cell<u64>>,
    entry: Cell<u64>,
}

impl MagnifierControllerState {
    fn invalidate(&self) {
        self.revision.set(self.revision.get().wrapping_add(1));
        incular_animation::scheduler::schedule_frame();
    }

    fn remove(&self) {
        if self.overlay.borrow_mut().take().is_some() {
            self.invalidate();
        }
    }
}

/// Controls an optional magnifier overlay and its entry and exit animation.
#[derive(Clone, Default)]
pub struct MagnifierController(Rc<MagnifierControllerState>);

impl MagnifierController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts an optional transition at its dismissed value. The caller
    /// can observe or drive the same animation controller.
    #[must_use]
    pub fn with_animation(animation: incular_animation::AnimationController) -> Self {
        animation.set_value(0.);
        Self(Rc::new(MagnifierControllerState {
            animation: Some(animation),
            ..MagnifierControllerState::default()
        }))
    }

    /// Supplies the retained host for this controller's overlay.
    #[must_use]
    pub fn host(&self, child: impl Into<Widget>) -> Widget {
        self.host_with_foreground(child.into(), None)
    }

    /// Supplies a host with another overlay child above the magnifier.
    /// A backdrop lens does not sample pixels drawn by that higher child.
    #[must_use]
    pub fn host_below(
        &self,
        child: impl Into<Widget>,
        foreground: impl Into<Widget>,
    ) -> Widget {
        self.host_with_foreground(child.into(), Some(foreground.into()))
    }

    fn host_with_foreground(&self, child: Widget, foreground: Option<Widget>) -> Widget {
        let state = self.0.clone();
        Widget::stateful_builder(state.revision.clone(), move |_| {
            let lens = state.overlay.borrow().clone().map(|builder| {
                let root = Widget::from(crate::Builder::new(move |context| builder(context)));
                Widget::from(IgnorePointer::new(root)).with_key(state.entry.get())
            });
            let overlay = if let Some(foreground) = foreground.clone() {
                let lens = lens.unwrap_or_else(|| SizedBox::shrink().into());
                Some(Stack::new([lens, foreground])
                    .fit(crate::StackFit::Passthrough)
                    .clip_behavior(Clip::None)
                    .into())
            } else {
                lens
            };
            let mut portal = crate::OverlayPortal::new(child.clone())
                .role(crate::TransientRole::Tooltip)
                .root_overlay(true)
                .show(overlay.is_some());
            if let Some(overlay) = overlay {
                portal = portal.overlay_child(overlay);
            }
            portal.into()
        })
    }

    /// Whether the lens has an overlay entry, even during its exit animation.
    #[must_use]
    pub fn has_overlay(&self) -> bool {
        self.0.overlay.borrow().is_some()
    }

    /// True when a lens exists and is entering or fully shown.
    #[must_use]
    pub fn shown(&self) -> bool {
        self.has_overlay()
            && self.0.animation.as_ref().is_none_or(|animation| animation.is_forward_or_completed())
    }

    /// Shows a new overlay entry. Replacement does not play an exit
    /// animation; a prior hide cannot remove the replacement.
    pub fn show(
        &self,
        now: incular_core::time::Instant,
        builder: impl for<'a> Fn(&crate::BuildContext<'a>) -> Widget + 'static,
    ) -> incular_animation::TickerFuture {
        self.0.overlay.replace(Some(Rc::new(builder)));
        self.0.entry.set(self.0.entry.get().wrapping_add(1));
        self.0.invalidate();
        self.0.animation.as_ref().map_or_else(
            incular_animation::TickerFuture::complete,
            |animation| animation.forward(now),
        )
    }

    /// Reverses the transition, optionally retaining its dismissed overlay.
    /// Without a transition, an ordinary hide removes it immediately.
    pub fn hide(
        &self,
        now: incular_core::time::Instant,
        remove_from_overlay: bool,
    ) -> incular_animation::TickerFuture {
        if !self.has_overlay() {
            return incular_animation::TickerFuture::complete();
        }
        let Some(animation) = self.0.animation.as_ref() else {
            if remove_from_overlay {
                self.remove_from_overlay();
            }
            return incular_animation::TickerFuture::complete();
        };
        let exit = animation.reverse(now);
        if remove_from_overlay {
            let state = Rc::downgrade(&self.0);
            let entry = self.0.entry.get();
            exit.when_complete(move || {
                if let Some(state) = state.upgrade()
                    && state.entry.get() == entry
                {
                    state.remove();
                }
            });
        }
        exit
    }

    /// Immediately removes the current overlay without animating out.
    pub fn remove_from_overlay(&self) {
        self.0.remove();
    }


    /// Flutter `shiftWithinBounds`: moves `rect`, which must fit, the least
    /// distance that puts it inside `bounds`.
    #[must_use]
    pub fn shift_within_bounds(rect: Rect, bounds: Rect) -> Rect {
        let right = |r: Rect| r.origin.x + r.size.width;
        let bottom = |r: Rect| r.origin.y + r.size.height;
        let mut shift = Offset::ZERO;
        if rect.origin.x < bounds.origin.x {
            shift.x = bounds.origin.x - rect.origin.x;
        } else if right(rect) > right(bounds) {
            shift.x = right(bounds) - right(rect);
        }
        if rect.origin.y < bounds.origin.y {
            shift.y = bounds.origin.y - rect.origin.y;
        } else if bottom(rect) > bottom(bounds) {
            shift.y = bottom(bounds) - bottom(rect);
        }
        Rect::from_origin_size(rect.origin + shift, rect.size)
    }
}

/// Flutter `MagnifierDecoration`.
#[derive(Clone)]
pub struct MagnifierDecoration {
    /// Defaults to 1.
    pub opacity: f32,
    pub shadows: Vec<BoxShadow>,
    /// Defaults to a square-cornered [`RoundedRectangleBorder`].
    pub shape: Rc<dyn ShapeBorder>,
}

impl Default for MagnifierDecoration {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            shadows: Vec::new(),
            shape: Rc::new(RoundedRectangleBorder::default()),
        }
    }
}

/// Flutter `RawMagnifier`'s configuration.
#[derive(Clone)]
pub struct RawMagnifier {
    pub child: Option<Widget>,
    pub decoration: MagnifierDecoration,
    /// Defaults to [`Clip::None`].
    pub clip_behavior: Clip,
    /// Where the magnifier's center points, relative to its center.
    pub focal_point_offset: Offset,
    /// Defaults to 1, true to size.
    pub magnification_scale: f32,
    pub size: Size,
}

/// Why a magnification scale was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MagnifierScaleError {
    /// A scale of zero results in undefined behavior.
    Zero,
}

impl std::fmt::Display for MagnifierScaleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Zero => f.write_str("Magnification scale of 0 results in undefined behavior."),
        }
    }
}

impl std::error::Error for MagnifierScaleError {}

impl RawMagnifier {
    #[must_use]
    pub fn new(size: Size) -> Self {
        Self {
            child: None,
            decoration: MagnifierDecoration::default(),
            clip_behavior: Clip::None,
            focal_point_offset: Offset::ZERO,
            magnification_scale: 1.0,
            size,
        }
    }

    /// Sets the magnification; zero is undefined.
    ///
    /// # Panics
    ///
    /// Panics when `scale` is zero. Use [`Self::try_magnification_scale`] to
    /// handle that case.
    #[must_use]
    pub fn magnification_scale(self, scale: f32) -> Self {
        self.try_magnification_scale(scale)
            .expect("Magnification scale of 0 results in undefined behavior.")
    }

    /// Sets the magnification, or reports a zero scale.
    ///
    /// # Errors
    ///
    /// Returns [`MagnifierScaleError::Zero`] when `scale` is zero.
    pub fn try_magnification_scale(mut self, scale: f32) -> Result<Self, MagnifierScaleError> {
        if scale == 0.0 {
            return Err(MagnifierScaleError::Zero);
        }
        self.magnification_scale = scale;
        Ok(self)
    }

    #[must_use]
    pub fn focal_point_offset(mut self, offset: Offset) -> Self {
        self.focal_point_offset = offset;
        self
    }

    #[must_use]
    pub fn decoration(mut self, decoration: MagnifierDecoration) -> Self {
        self.decoration = decoration;
        self
    }

    #[must_use]
    pub fn clip_behavior(mut self, clip: Clip) -> Self {
        self.clip_behavior = clip;
        self
    }

    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    /// `_RenderMagnification.paint`'s backdrop matrix for a magnifier whose
    /// top-left corner is at `origin`: scaled by the magnification about the
    /// focal point, which lands on the magnifier's center.
    #[must_use]
    pub fn backdrop_transform(&self, origin: Offset) -> Transform {
        let scale = self.magnification_scale;
        let center = Offset::new(
            origin.x + self.size.width / 2.0,
            origin.y + self.size.height / 2.0,
        );
        let translation = Offset::new(
            scale * (-self.focal_point_offset.x - center.x) + center.x,
            scale * (-self.focal_point_offset.y - center.y) + center.y,
        );
        Transform::translation(translation).then(Transform::scale(scale))
    }
}

impl From<RawMagnifier> for Widget {
    /// `RawMagnifier.build`.
    fn from(value: RawMagnifier) -> Self {
        let RawMagnifier {
            child,
            decoration,
            clip_behavior,
            size,
            ..
        } = value.clone();
        let bounds = Rect::from_origin_size(Offset::ZERO, size);
        let lens = match child {
            Some(child) => SizedBox::from_size(size).child(child),
            None => SizedBox::from_size(size),
        };
        // The magnified image, clipped to the shape's outer path.
        let magnified = ClipPath::new(
            Arc::new(decoration.shape.outer_path(bounds)),
            Opacity::new(
                decoration.opacity,
                BackdropFilter::matrix(value.backdrop_transform(Offset::ZERO), lens),
            ),
        );
        // The styling comes after the backdrop filter so that the magnifier
        // does not see it, with the inside of the shape clipped out.
        let negative = Path::rect_excluding(LARGEST, &decoration.shape.inner_path(bounds));
        let style = IgnorePointer::new(Opacity::new(
            decoration.opacity,
            ClipPath::new(
                Arc::new(negative),
                DecoratedShapeBox::new(
                    ShapeDecoration {
                        color: None,
                        gradient: None,
                        aligned_gradient: None,
                        shadows: decoration.shadows,
                        image: None,
                        shape: decoration.shape,
                    },
                    SizedBox::from_size(size),
                ),
            )
            .clip_behavior(clip_behavior),
        ));
        Stack::new([Widget::from(magnified), style.into()])
            .alignment(Alignment::CENTER)
            .clip_behavior(Clip::None)
            .into()
    }
}
