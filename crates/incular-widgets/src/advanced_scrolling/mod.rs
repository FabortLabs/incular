//! Focused, renderer-neutral implementations for the advanced scrolling
//! widgets that still need a retained-tree adapter.
//!
//! The modules in this directory deliberately stop at the same boundary as
//! `incular-scroll`: they own controller state, viewport geometry, child
//! virtualization, transforms, and hit-test decisions, while the tree adapter
//! is kept as a small integration patch for the master agent. This keeps the
//! algorithms testable without adding a second widget or sliver protocol.

pub mod draggable;
pub mod raw_scrollbar;
mod scrollbar_painter;
pub(crate) use scrollbar_painter::paint_scrollbar;
pub use scrollbar_painter::{ScrollbarPaintError, ScrollbarPainter, ScrollbarPainterStyle};
mod signed_wheel;
pub mod two_dimensional;
pub mod wheel;
pub(crate) use wheel::WheelSelectionReporter;

pub use draggable::{
    DraggableAnimationStep, DraggableControllerInUse, DraggableExtentError,
    DraggableNotificationSubscription, DraggableScrollableActuator, DraggableScrollableController,
    DraggableScrollableNotification, DraggableScrollableSheet, DraggableScrollableState,
    DraggableSheetDelta, DraggableSheetExtent, DraggableSizeAnimation, DraggableSnap,
    DraggableSnapError, DraggableSnapTarget,
};
pub use raw_scrollbar::{
    RawScrollbar, RawScrollbarGeometry, RawScrollbarOrientation, RawScrollbarStyle,
    ScrollbarCursorState,
};
pub(crate) use raw_scrollbar::{
    RawScrollbarPart, ScrollbarFade, ScrollbarFadeCommand, animate_scrollbar_track_page,
    scrollbar_rect_contains,
};
pub use signed_wheel::{SignedWheelLayout, SignedWheelViewport};
pub(crate) use two_dimensional::TwoDimensionalCellDataEntry;
pub use two_dimensional::{
    CacheExtentStyle, ChildVicinity, DiagonalDragBehavior, InvalidChildVicinity,
    TwoDimensionalCellData, TwoDimensionalCellParentData, TwoDimensionalChildDelegate,
    TwoDimensionalChildLayout, TwoDimensionalConfigError, TwoDimensionalConstraints,
    TwoDimensionalScrollDelta, TwoDimensionalScrollView, TwoDimensionalScrollable,
    TwoDimensionalScrollableState, TwoDimensionalViewport, TwoDimensionalViewportLayout,
    TwoDimensionalViewportParentData,
};
pub use wheel::{
    ChangeReportingBehavior, FixedExtentScrollController, ListWheelScrollView, ListWheelViewport,
    WheelChildDelegate, WheelChildLayout, WheelConfigError, WheelLayout, WheelMatrix,
    WheelProjection,
};

pub(crate) use raw_scrollbar::ScrollbarCursor;

pub(crate) use wheel::WheelBandPaint;
