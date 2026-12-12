//! Renderer-independent layout policy and configuration.
//!
//! This crate deliberately contains no widget or render-object types. It
//! provides the values a layout engine needs (constraints, alignment, insets)
//! together with deterministic algorithms that operate on measured child
//! sizes. A widget tree can use these algorithms without making layout depend
//! on a particular renderer or widget representation.

mod algorithms;
mod descriptors;
mod geometry;

pub use algorithms::{
    AlignmentChild, BaselineChild, FlexChild, StackChild, StackPosition, TableChild, WrapChild,
    align_child, aspect_ratio_size, layout_align, layout_aspect_ratio, layout_baseline,
    layout_center, layout_constrained_box, layout_flex, layout_flex_into,
    layout_fractionally_sized, layout_padding, layout_sized_box, layout_stack, layout_table,
    layout_unconstrained_box, layout_wrap, layout_wrap_with_overflow, place_table_columns,
    place_table_slots, position_dependent_box, positioned_axis_size, round_intrinsic_step,
    stack_child_geometry, stack_size, table_column_widths, table_column_widths_from_intrinsics,
    table_policy_intrinsic_widths, table_row_metrics,
};
pub use descriptors::{
    Align, AspectRatio, Baseline, BaselineType, Center, Clip, Column, ConstrainedBox, Flex,
    FractionallySizedBox, LayoutOptions, Offstage, Padding, Positioned, Row, SizedBox, Stack,
    StackFit, Table, TableCellVerticalAlignment, TableColumnWidth, UnconstrainedBox, Visibility,
    Wrap,
};
pub use geometry::{BaselineOffset, ChildLayout, LayoutResult};
pub use incular_config::{
    Alignment, AlignmentDirectional, Axis, AxisDirection, ConstraintError, Constraints,
    CrossAxisAlignment, EdgeInsets, FlexFit, MainAxisAlignment, MainAxisSize, TextDirection,
    VerticalDirection, WrapAlignment, WrapCrossAlignment,
};

// Re-exporting the small geometry values makes the layout API convenient while
// retaining `incular-core` as their canonical owner.
pub use incular_core::{Offset, Rect, Size};
