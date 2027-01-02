//! Retained render-node storage.
//!
//! `WidgetTree` owns render-node identity and orchestration. This module owns
//! the representation of an individual retained render node. Common topology,
//! geometry and dirtiness stay on [`RenderNode`]; feature-local mutable state
//! is stored only in the corresponding closed [`RenderFeatureState`] variant.

use std::{
    ops::{Deref, DerefMut},
    rc::Rc,
    sync::Arc,
};

use incular_config::Constraints;
use incular_core::fast_hash::FastHashMap;
use incular_core::{DirtyFlags, Offset, Size};
use incular_text::{
    BoxHeightStyle, BoxWidthStyle, TextDocumentLayout, TextGeometry, TextLayout, TextPainterBox,
    TextRange,
};

use crate::{
    advanced_scrolling::draggable::DraggableSheetConfig,
    advanced_scrolling::{
        DraggableScrollableState, ListWheelViewport, RawScrollbar, SignedWheelLayout,
        SignedWheelViewport, TwoDimensionalViewport, TwoDimensionalViewportLayout, WheelLayout,
    },
    tree::{ButtonState, ElementId, RenderKind, RenderObjectId, Widget},
};

mod layers;
mod shared_kinds;
mod update;
pub(crate) use layers::{GridStretchPaint, RenderLayers, ScrollbarThumbPaint};

/// The floating caret and, during drag only, its nearest text position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FloatingCaretPaint {
    pub(crate) rect: incular_core::Rect,
    pub(crate) anchor: Option<(usize, incular_text::TextAffinity)>,
}

/// Geometry that is meaningful for every retained render node.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct RenderGeometry {
    pub(crate) size: Size,
    pub(crate) offset: Offset,
    pub(crate) constraints: Option<Constraints>,
    pub(crate) baseline: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RenderButtonState {
    pub(crate) visual: ButtonState,
    pub(crate) hovered: bool,
    pub(crate) pressed: bool,
    pub(crate) focused: bool,
}

impl Default for RenderButtonState {
    fn default() -> Self {
        Self {
            visual: ButtonState::Normal,
            hovered: false,
            pressed: false,
            focused: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ParagraphHandleBinding {
    pub(crate) range: TextRange,
    pub(crate) links: [Option<incular_rendering::LayerLink>; 2],
}

#[derive(Clone, Debug)]
pub(crate) struct ParagraphHandleBindings {
    pub(crate) owner: (ElementId, crate::SelectionAreaController),
    pub(crate) ranges: Vec<ParagraphHandleBinding>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct RenderTextState {
    pub(crate) layout: Option<Arc<TextLayout>>,
    /// Width available for position-only alignment updates, when the box
    /// is width-constrained and there are no inline child offsets to move.
    pub(crate) fixed_alignment_width: Option<f32>,
    paragraph_extras: Option<Box<RenderParagraphExtras>>,
}

#[derive(Clone, Debug, Default)]
struct RenderParagraphExtras {
    /// Set only when a rich paragraph omitted one or more inline children.
    inline_visible_children: Option<Box<[RenderObjectId]>>,
    handle_bindings: Option<Rc<ParagraphHandleBindings>>,
}

impl RenderTextState {
    pub(crate) fn paragraph_handle_bindings(&self) -> Option<&Rc<ParagraphHandleBindings>> {
        self.paragraph_extras.as_ref()?.handle_bindings.as_ref()
    }

    pub(crate) fn set_paragraph_handle_bindings(
        &mut self,
        value: Option<Rc<ParagraphHandleBindings>>,
    ) {
        if value.is_some() {
            self.paragraph_extras
                .get_or_insert_with(Default::default)
                .handle_bindings = value;
        } else if let Some(extra) = &mut self.paragraph_extras {
            extra.handle_bindings = None;
            if extra.inline_visible_children.is_none() {
                self.paragraph_extras = None;
            }
        }
    }

    fn set_inline_visible_children(&mut self, value: Option<Box<[RenderObjectId]>>) {
        if value.is_some() {
            self.paragraph_extras
                .get_or_insert_with(Default::default)
                .inline_visible_children = value;
        } else if let Some(extra) = &mut self.paragraph_extras {
            extra.inline_visible_children = None;
            if extra.handle_bindings.is_none() {
                self.paragraph_extras = None;
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct RenderSelectableTextState {
    pub(crate) text: RenderTextState,
    pub(crate) focused: bool,
}

/// The children of a flow or slotted layout in the order they paint.
#[derive(Clone, Debug, Default)]
pub(crate) struct RenderPaintOrder {
    pub(crate) children: Vec<RenderObjectId>,
}

/// A text field's laid-out text, read through its line geometry.
#[derive(Clone, Debug)]
pub(crate) enum FieldLayout {
    Whole(
        Arc<TextLayout>,
        Option<Rc<crate::tree::password_echo::PasswordProjection>>,
    ),
    Paragraphs(Arc<TextDocumentLayout>),
}

impl FieldLayout {
    pub(crate) fn display_byte_for_masked(&self, masked: usize) -> usize {
        match self {
            Self::Whole(_, Some(echo)) => echo.display_byte(masked),
            _ => masked,
        }
    }

    pub(crate) fn masked_byte_for_display(&self, display: usize) -> usize {
        match self {
            Self::Whole(_, Some(echo)) => echo.masked_byte(display),
            _ => display,
        }
    }

    /// Per-range glyph colors of a styled layout; empty for a single style
    /// or a paragraph layout.
    pub(crate) fn color_runs(&self) -> &[incular_text::TextColorRun] {
        match self {
            Self::Whole(layout, _) => &layout.color_runs,
            Self::Paragraphs(_) => &[],
        }
    }

    pub(crate) fn boxes_for_selection(
        &self,
        range: TextRange,
        height_style: BoxHeightStyle,
        width_style: BoxWidthStyle,
    ) -> Vec<TextPainterBox> {
        match self {
            Self::Whole(layout, _) => layout.boxes_for_selection(range, height_style, width_style),
            Self::Paragraphs(layout) => {
                layout.boxes_for_selection(range, height_style, width_style)
            }
        }
    }

    pub(crate) fn same_layout(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Whole(left, _), Self::Whole(right, _)) => Arc::ptr_eq(left, right),
            (Self::Paragraphs(left), Self::Paragraphs(right)) => Arc::ptr_eq(left, right),
            _ => false,
        }
    }

    fn geometry(&self) -> &dyn TextGeometry {
        match self {
            Self::Whole(layout, _) => &**layout,
            Self::Paragraphs(layout) => &**layout,
        }
    }
}

impl TextGeometry for FieldLayout {
    fn metrics(&self) -> incular_text::TextMetrics {
        self.geometry().metrics()
    }

    fn line_count(&self) -> usize {
        self.geometry().line_count()
    }

    fn get_line(&self, index: usize) -> Option<incular_text::TextLineRef<'_>> {
        self.geometry().get_line(index)
    }

    fn lines(&self) -> incular_text::TextLines<'_> {
        self.geometry().lines()
    }

    fn lines_between(&self, top: f32, bottom: f32) -> incular_text::TextLines<'_> {
        self.geometry().lines_between(top, bottom)
    }

    fn line_for_offset(&self, byte: usize) -> usize {
        self.geometry().line_for_offset(byte)
    }

    fn line_caret_positions(&self, line: usize) -> &[incular_text::TextCaretPosition] {
        self.geometry().line_caret_positions(line)
    }
}

/// Runtime cursor sample stored separately from paragraph layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CursorFrame {
    #[default]
    Unmanaged,
    Hidden,
    Blinking(u8),
    Steady(u8),
}

impl CursorFrame {
    pub(crate) const fn sampled_alpha(self) -> Option<u8> {
        match self {
            Self::Unmanaged => None,
            Self::Hidden => Some(0),
            Self::Blinking(alpha) | Self::Steady(alpha) => Some(alpha),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct HandwritingGeometry {
    pub(crate) layout: FieldLayout,
    pub(crate) paint_offset: Offset,
    pub(crate) size: Size,
    pub(crate) box_style: (BoxHeightStyle, BoxWidthStyle),
    pub(crate) rects: Rc<[incular_platform::FlutterSelectionRect]>,
}

/// Vertical caret movement remembers its visual line and column even
/// when the selected caret falls back to a document edge.
#[derive(Clone, Copy, Debug)]
pub(crate) struct VerticalCaretRun {
    pub(crate) selection_revision: u64,
    pub(crate) line: usize,
    pub(crate) x: f32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct RenderTextFieldState {
    pub(crate) text: RenderTextState,
    /// The paragraph-by-paragraph layout of a field built with
    /// `EditableText::paragraph_layout`; `text.layout` is then empty.
    pub(crate) document: Option<Arc<TextDocumentLayout>>,
    pub(crate) password_echo: Option<Box<crate::tree::password_echo::PasswordEchoState>>,
    pub(crate) content_revision: u64,
    pub(crate) visual_revision: u64,
    pub(crate) vertical_caret_run: Option<VerticalCaretRun>,
    pub(crate) scroll_x: f32,
    /// Revision of the optional isolated clip inside the editor picture.
    pub(crate) clip_picture_generation: u64,
    pub(crate) editable_paint: Option<Box<crate::editable_paint::EditorPaintRecording>>,
    pub(crate) scroll_y: f32,
    pub(crate) focused: bool,
    pub(crate) cursor_frame: CursorFrame,
    pub(crate) floating_cursor: Option<FloatingCaretPaint>,
    pub(crate) handwriting_placeholder_from_end: Option<usize>,
    pub(crate) autocorrection_prompt: Option<(
        incular_text::TextEditingController,
        u64,
        incular_text::TextRange,
    )>,
    /// The editing value (content revision and selection), focus and size
    /// whose caret the scroll offsets last revealed. Like Flutter's
    /// `_scheduleShowCaretOnScreen`, the caret is brought into view only
    /// when these change, so an explicit scroll is not undone on repaint.
    /// A new size stands in for `didChangeMetrics`: when the field narrows
    /// (the keyboard resizes the view, or a sibling appears beside it) the
    /// caret is brought back into view.
    pub(crate) revealed: Option<(u64, incular_text::TextSelection, bool, incular_core::Size)>,
    /// The spell check answer the layout was built from.
    pub(crate) spell_revision: u64,
    pub(crate) spell_selection_visible: bool,
    /// Cached on demand by a handwriting-capable host, not ordinary layout.
    pub(crate) handwriting_geometry: std::cell::RefCell<Option<Box<HandwritingGeometry>>>,
    /// Styled runs of the laid-out text that carry a decoration, painted
    /// over the glyphs (misspelled words and a decorated field style).
    pub(crate) decorations: Arc<[incular_text::StyledTextRun]>,
}

impl RenderTextFieldState {
    pub(crate) fn retire_password_echo(&mut self) -> bool {
        self.password_echo
            .as_mut()
            .is_some_and(|echo| echo.retire())
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct RenderRawScrollbarState {
    pub(crate) scrollbar: Option<RawScrollbar>,
    pub(crate) geometry: Option<crate::RawScrollbarGeometry>,
}

/// Overlay-scrollbar interaction state owned by scroll viewports.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct RenderScrollState {
    pub(crate) hovered: bool,
    pub(crate) dragging: bool,
    /// Flutter's scrollbar fade-out machinery for this viewport.
    pub(crate) fade: crate::advanced_scrolling::ScrollbarFade,
    /// The last observed controller offset, to notice scrolling.
    pub(crate) last_offset: Option<f32>,
    /// Whether the controller had a live activity when last observed.
    pub(crate) was_active: bool,
}

impl RenderScrollState {
    pub(crate) fn record_scroll_activity_for_fade(&mut self, offset: f32, active: bool) {
        use crate::advanced_scrolling::ScrollbarFadeCommand;

        let scrolled = self.last_offset.is_some_and(|last| last != offset);
        self.last_offset = Some(offset);
        if scrolled {
            self.fade.queue(ScrollbarFadeCommand::Forward);
            self.fade.queue(ScrollbarFadeCommand::CancelTimer);
        }
        if (scrolled || self.was_active) && !active && !self.dragging {
            self.fade.queue(ScrollbarFadeCommand::StartTimer);
        }
        self.was_active = active;
    }
}

pub(crate) struct RetainedWheelRow {
    pub(crate) render: RenderObjectId,
    pub(crate) layer: incular_rendering::LayerId,
    pub(crate) source_y: f32,
    /// Maps the logical flat row's viewport coordinates to the painted plane.
    pub(crate) flat_to_paint: crate::WheelMatrix,
}

#[derive(Default)]
pub(crate) struct RenderWheelState {
    pub(crate) viewport: Option<Box<ListWheelViewport<Widget>>>,
    pub(crate) layout: Option<WheelLayout<Widget>>,
    pub(crate) signed_viewport: Option<Box<SignedWheelViewport<Widget>>>,
    pub(crate) signed_layout: Option<SignedWheelLayout<Widget>>,
    pub(crate) front_facing_children: Vec<RenderObjectId>,
    pub(crate) projected_rows: Vec<RetainedWheelRow>,
    pub(crate) band_group: Option<incular_rendering::LayerId>,
    pub(crate) selection: crate::advanced_scrolling::WheelSelectionReporter,
}

#[derive(Default)]
pub(crate) struct RenderDraggableSheetState {
    pub(crate) state: Option<DraggableScrollableState>,
    pub(crate) mounted_config: Option<Rc<DraggableSheetConfig<Widget>>>,
}

#[derive(Default)]
pub(crate) struct RenderTwoDimensionalState {
    pub(crate) viewport: Option<Box<TwoDimensionalViewport<Widget>>>,
    pub(crate) layout: Option<TwoDimensionalViewportLayout<Widget>>,
    /// Offsets of the cells kept alive outside `layout`, in child order.
    pub(crate) parked_offsets: Vec<Offset>,
    // Requests follow the mounted element rather than its current vicinity,
    // so a keyed reorder cannot give the request to another cell.
    pub(crate) keep_alive: FastHashMap<ElementId, u8>,
    restoration: Option<GridRestorationBinding>,
    pub(crate) descendant_restoration: Option<Rc<crate::navigation::RestorationEnvironment>>,
    pub(crate) scrollable_scope: Option<Rc<crate::TwoDimensionalScrollableState>>,
}

struct GridRestorationBinding {
    bucket: incular_core::RestorationScope,
    axes: [(
        incular_scroll::ScrollController,
        incular_core::RestorationScope,
    ); 2],
    key: incular_core::RestorationKey,
}

impl GridRestorationBinding {
    fn new(
        bucket: incular_core::RestorationScope,
        horizontal: &incular_scroll::ScrollController,
        vertical: &incular_scroll::ScrollController,
    ) -> Self {
        use crate::advanced_scrolling::two_dimensional::grid_restoration_axis_id;
        use incular_config::Axis;
        let child = |axis| {
            bucket.child(
                incular_core::RestorationKey::new(grid_restoration_axis_id(axis))
                    .expect("fixed grid restoration scope"),
            )
        };
        let axes = [
            (horizontal.clone(), child(Axis::Horizontal)),
            (vertical.clone(), child(Axis::Vertical)),
        ];
        let key = incular_core::RestorationKey::new("offset").expect("fixed grid offset key");
        for (controller, scope) in &axes {
            controller.bind_restoration(scope.clone(), key.clone());
        }
        Self { bucket, axes, key }
    }
}

impl Drop for GridRestorationBinding {
    fn drop(&mut self) {
        for (controller, scope) in &self.axes {
            controller.unbind_restoration_if(scope, &self.key);
        }
    }
}

impl RenderTwoDimensionalState {
    pub(crate) fn sync_scrollable_scope(
        &mut self,
        bucket: Option<incular_core::RestorationScope>,
        horizontal: &incular_scroll::ScrollController,
        vertical: &incular_scroll::ScrollController,
        options: Option<crate::advanced_scrolling::two_dimensional::TwoDimensionalScrollOptions>,
    ) {
        if let Some(options) = options {
            self.scrollable_scope
                .get_or_insert_with(|| {
                    Rc::new(crate::TwoDimensionalScrollableState::new(
                        horizontal, vertical, options,
                    ))
                })
                .sync(horizontal, vertical, options);
            self.descendant_restoration
                .get_or_insert_with(
                    || Rc::new(crate::navigation::RestorationEnvironment::tracked()),
                )
                .update(bucket.clone());
        } else {
            self.descendant_restoration = None;
            self.scrollable_scope = None;
        }
        let unchanged = match (&self.restoration, &bucket) {
            (Some(binding), Some(bucket)) => {
                binding.bucket.same_location(bucket)
                    && &binding.axes[0].0 == horizontal
                    && &binding.axes[1].0 == vertical
            }
            (None, None) => true,
            _ => false,
        };
        if !unchanged {
            // Release the old binding before loading the new bucket,
            // including when a live scene is restored from a replacement.
            drop(self.restoration.take());
            self.restoration =
                bucket.map(|bucket| GridRestorationBinding::new(bucket, horizontal, vertical));
        }
    }

    const EXPLICIT_KEEP_ALIVE: u8 = 4;

    pub(crate) fn update_keep_alive(
        &mut self,
        cell: ElementId,
        source: crate::scrolling::SliverKeepAliveSource,
        keep: bool,
    ) -> bool {
        use crate::scrolling::SliverKeepAliveSource::{Automatic, Explicit, Focus};
        let flag = match source {
            Automatic => 1,
            Focus => 2,
            Explicit => Self::EXPLICIT_KEEP_ALIVE,
        };
        let previous = self.keep_alive.get(&cell).copied().unwrap_or(0);
        let next = if keep {
            previous | flag
        } else {
            previous & !flag
        };
        if previous == next {
            return false;
        }
        if next == 0 {
            self.keep_alive.remove(&cell);
        } else {
            self.keep_alive.insert(cell, next);
        }
        (previous == 0) != (next == 0)
    }

    pub(crate) fn retain_mounted_keep_alive(
        &mut self,
        mut mounted_explicit: impl FnMut(ElementId) -> Option<bool>,
    ) {
        self.keep_alive.retain(|&cell, flags| {
            let Some(explicit) = mounted_explicit(cell) else {
                return false;
            };
            if !explicit {
                *flags &= !Self::EXPLICIT_KEEP_ALIVE;
            }
            *flags != 0
        });
    }
}

/// Retained divider positions for tables that paint a visible border.
#[derive(Default)]
pub(crate) struct RenderTableBorderState {
    pub(crate) size: Size,
    pub(crate) rows: Vec<f32>,
    pub(crate) columns: Vec<f32>,
}

/// Closed set of feature-local mutable state. This is deliberately not an
/// `Any` property bag; the payload constructor derives the state from kind.
pub(crate) enum RenderFeatureState {
    None,
    // The only state of three words. The tag fits in its padding as long as
    // every other state takes at most two.
    Text(RenderTextState),
    SelectableText(Box<RenderSelectableTextState>),
    // Boxed: text fields are rare and their state is the largest.
    TextField(Box<RenderTextFieldState>),
    Button(RenderButtonState),
    RawScrollbar(Box<RenderRawScrollbarState>),
    // Boxed: the scrollbar fade makes this the second-largest state.
    Scroll(Box<RenderScrollState>),
    Wheel(Box<RenderWheelState>),
    DraggableSheet(RenderDraggableSheetState),
    TwoDimensional(Box<RenderTwoDimensionalState>),
    TableBorder(Box<RenderTableBorderState>),
    Flow(Box<RenderPaintOrder>),
    Slotted(Box<RenderPaintOrder>),
    /// The alphabetic metric is in `RenderNode::baseline`; `None` here
    /// means the ideographic metric is absent, not an alphabetic fallback.
    BaselineMetrics(Option<f32>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FeatureClass {
    None,
    Text,
    SelectableText,
    TextField,
    Button,
    RawScrollbar,
    Scroll,
    Wheel,
    DraggableSheet,
    TwoDimensional,
    TableBorder,
    Flow,
    Slotted,
    BaselineMetrics,
}

impl RenderFeatureState {
    fn class_for(kind: &RenderKind) -> FeatureClass {
        match kind {
            RenderKind::Text { .. } | RenderKind::Banner { .. } => FeatureClass::Text,
            RenderKind::SelectableText { .. } => FeatureClass::SelectableText,
            RenderKind::TextField(_) => FeatureClass::TextField,
            RenderKind::Button { .. } => FeatureClass::Button,
            RenderKind::RawScrollbar { .. } => FeatureClass::RawScrollbar,
            RenderKind::Scroll { .. } | RenderKind::SliverViewport { .. } => FeatureClass::Scroll,
            RenderKind::ListWheelScrollView { .. } | RenderKind::ListWheelViewport { .. } => {
                FeatureClass::Wheel
            }
            RenderKind::DraggableScrollableSheet { .. } => FeatureClass::DraggableSheet,
            RenderKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::Flow(_),
            } => FeatureClass::Flow,
            RenderKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::Slotted(_),
            } => FeatureClass::Slotted,
            RenderKind::Baseline { .. }
            | RenderKind::Flex { .. }
            | RenderKind::Flexible { .. }
            | RenderKind::Positioned { .. }
            | RenderKind::ProxyLayout { .. }
            | RenderKind::Stack { .. }
            | RenderKind::IndexedStack { .. }
            | RenderKind::Wrap { .. }
            | RenderKind::ListBody { .. }
            | RenderKind::OverflowBar { .. }
            | RenderKind::Align { .. }
            | RenderKind::Padding { .. }
            | RenderKind::Constrained { .. }
            | RenderKind::Limited { .. }
            | RenderKind::Unconstrained { .. }
            | RenderKind::FittedBox { .. }
            | RenderKind::AspectRatio { .. }
            | RenderKind::SizeObserver { .. }
            | RenderKind::AnimationTicker { .. }
            | RenderKind::LayoutBuilder
            | RenderKind::Overflow { .. }
            | RenderKind::SizedOverflow { .. }
            | RenderKind::Fractional { .. }
            | RenderKind::Visibility { .. }
            | RenderKind::ClipRect { .. }
            | RenderKind::ClipRRect { .. }
            | RenderKind::ClipOval { .. }
            | RenderKind::ClipPath { .. }
            | RenderKind::Gesture
            | RenderKind::RepaintBoundary
            | RenderKind::ConditionalRepaintBoundary { .. }
            | RenderKind::Opacity { .. }
            | RenderKind::ShaderMask { .. }
            | RenderKind::AnnotatedRegion { .. }
            | RenderKind::Leader { .. }
            | RenderKind::Follower { .. }
            | RenderKind::Translate { .. }
            | RenderKind::Transform { .. }
            | RenderKind::Scale { .. }
            | RenderKind::Affine { .. }
            | RenderKind::Rotation { .. }
            | RenderKind::Colored { .. }
            | RenderKind::CustomPaint { child: Some(_), .. }
            | RenderKind::Decorated { .. }
            | RenderKind::BackdropFilter { .. }
            | RenderKind::Blur { .. }
            | RenderKind::ImageFilterChain { .. }
            | RenderKind::ColorFiltered { .. }
            | RenderKind::CustomLayout {
                delegate:
                    crate::custom_layout::CustomLayoutDelegate::Single(_)
                    | crate::custom_layout::CustomLayoutDelegate::RenderBox(_),
            } => FeatureClass::BaselineMetrics,
            RenderKind::Table {
                border: Some(border),
                ..
            } if border.has_paint() => FeatureClass::TableBorder,
            RenderKind::TwoDimensionalScrollView { .. }
            | RenderKind::TwoDimensionalViewport { .. } => FeatureClass::TwoDimensional,
            _ => FeatureClass::None,
        }
    }

    fn class(&self) -> FeatureClass {
        match self {
            Self::None => FeatureClass::None,
            Self::Text(_) => FeatureClass::Text,
            Self::SelectableText(_) => FeatureClass::SelectableText,
            Self::TextField(_) => FeatureClass::TextField,
            Self::Button(_) => FeatureClass::Button,
            Self::RawScrollbar(_) => FeatureClass::RawScrollbar,
            Self::Scroll(_) => FeatureClass::Scroll,
            Self::Wheel(_) => FeatureClass::Wheel,
            Self::DraggableSheet(_) => FeatureClass::DraggableSheet,
            Self::TwoDimensional(_) => FeatureClass::TwoDimensional,
            Self::TableBorder(_) => FeatureClass::TableBorder,
            Self::Flow(_) => FeatureClass::Flow,
            Self::Slotted(_) => FeatureClass::Slotted,
            Self::BaselineMetrics(_) => FeatureClass::BaselineMetrics,
        }
    }

    fn for_kind(kind: &RenderKind) -> Self {
        match kind {
            RenderKind::ListWheelScrollView { config }
            | RenderKind::ListWheelViewport { config } => {
                let mut state = Box::new(RenderWheelState {
                    viewport: Some(Box::new(config.instantiate())),
                    ..RenderWheelState::default()
                });
                config.create_or_update_signed_model(&mut state.signed_viewport);
                Self::Wheel(state)
            }
            RenderKind::TwoDimensionalScrollView { config }
            | RenderKind::TwoDimensionalViewport { config } => {
                Self::TwoDimensional(Box::new(RenderTwoDimensionalState {
                    viewport: Some(Box::new(config.instantiate())),
                    ..RenderTwoDimensionalState::default()
                }))
            }
            _ => match Self::class_for(kind) {
                FeatureClass::None => Self::None,
                FeatureClass::Text => Self::Text(RenderTextState::default()),
                FeatureClass::SelectableText => Self::SelectableText(Box::default()),
                FeatureClass::TextField => Self::TextField(Box::default()),
                FeatureClass::Button => Self::Button(RenderButtonState::default()),
                FeatureClass::RawScrollbar => Self::RawScrollbar(Box::default()),
                FeatureClass::Scroll => Self::Scroll(Box::default()),
                FeatureClass::Wheel => Self::Wheel(Box::default()),
                FeatureClass::DraggableSheet => {
                    Self::DraggableSheet(RenderDraggableSheetState::default())
                }
                FeatureClass::TwoDimensional => Self::TwoDimensional(Box::default()),
                FeatureClass::TableBorder => Self::TableBorder(Box::default()),
                FeatureClass::Flow => Self::Flow(Box::default()),
                FeatureClass::Slotted => Self::Slotted(Box::default()),
                FeatureClass::BaselineMetrics => Self::BaselineMetrics(None),
            },
        }
    }

    fn reconcile_for_kind(&mut self, kind: &RenderKind) {
        let expected = Self::class_for(kind);
        if self.class() != expected {
            *self = Self::for_kind(kind);
            return;
        }
        match (self, kind) {
            (
                Self::Wheel(state),
                RenderKind::ListWheelScrollView { config }
                | RenderKind::ListWheelViewport { config },
            ) => {
                match state.viewport.as_mut() {
                    Some(viewport) => config.update_runtime(viewport.as_mut()),
                    None => state.viewport = Some(Box::new(config.instantiate())),
                }
                config.create_or_update_signed_model(&mut state.signed_viewport);
                if state.signed_viewport.is_none() {
                    state.signed_layout = None;
                }
            }
            (
                Self::TwoDimensional(state),
                RenderKind::TwoDimensionalScrollView { config }
                | RenderKind::TwoDimensionalViewport { config },
            ) => match state.viewport.as_mut() {
                Some(viewport) => config.update_runtime(viewport.as_mut()),
                None => state.viewport = Some(Box::new(config.instantiate())),
            },
            _ => {}
        }
    }
}

impl FeatureClass {
    const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Text => "text",
            Self::SelectableText => "selectable-text",
            Self::TextField => "text-field",
            Self::Button => "button",
            Self::RawScrollbar => "raw-scrollbar",
            Self::Scroll => "scroll",
            Self::Wheel => "wheel",
            Self::DraggableSheet => "draggable-sheet",
            Self::TwoDimensional => "two-dimensional",
            Self::TableBorder => "table-border",
            Self::Flow => "flow",
            Self::Slotted => "slotted",
            Self::BaselineMetrics => "baseline-metrics",
        }
    }
}

/// One typed payload owned by a retained render node.
pub(crate) struct RenderObjectPayload {
    /// Shared so layout can hold the configuration while mutating the tree
    /// without deep-copying it.
    kind: Rc<RenderKind>,
    pub(crate) feature: RenderFeatureState,
    pub(crate) layers: RenderLayers,
    #[cfg(debug_assertions)]
    _allocation: incular_core::memory::allocations::ObjectLifetime,
}

impl RenderObjectPayload {
    pub(crate) fn new(kind: RenderKind, layers: RenderLayers) -> Self {
        let feature = RenderFeatureState::for_kind(&kind);
        Self {
            kind: shared_kinds::retained_kind(kind),
            feature,
            layers,
            #[cfg(debug_assertions)]
            _allocation: incular_core::memory::allocations::ObjectLifetime::new(
                "rendering",
                "RenderObject",
            ),
        }
    }

    pub(crate) fn kind(&self) -> &RenderKind {
        &self.kind
    }

    /// A cheap handle on the configuration for callers that must keep it
    /// while mutating the tree.
    pub(crate) fn shared_kind(&self) -> Rc<RenderKind> {
        Rc::clone(&self.kind)
    }

    pub(crate) fn kind_mut(&mut self) -> &mut RenderKind {
        Rc::make_mut(&mut self.kind)
    }

    /// Replace declarative configuration while preserving local retained state
    /// only when the render kind owns the same feature-state family.
    pub(crate) fn replace_kind(&mut self, kind: RenderKind) {
        if let RenderFeatureState::Text(state) = &mut self.feature
            && state.paragraph_handle_bindings().is_some()
            && !update::paragraph_span_layout_is_unchanged(&self.kind, &kind)
        {
            // A layout-level span replacement retires the old selectable
            // fragments; paint detaches any leaders they used to publish.
            state.set_paragraph_handle_bindings(None);
        }
        self.feature.reconcile_for_kind(&kind);
        self.kind = shared_kinds::retained_kind(kind);
    }
}

/// Persistent render-tree node. The shell intentionally contains no feature-
/// specific fields.
pub(crate) struct RenderNode {
    pub(crate) parent: Option<RenderObjectId>,
    pub(crate) children: crate::tree::ChildIds<RenderObjectId>,
    pub(crate) geometry: RenderGeometry,
    pub(crate) dirty: DirtyFlags,
    /// Retained for state while excluded from presentation by its parent.
    pub(crate) parked: bool,
    /// A sliver cache child keeps layout and semantics without a paint layer.
    pub(crate) sliver_cache_only: bool,
    /// Boxed: only children of clipped or faded slivers have them.
    pub(crate) parent_sliver_layers:
        Option<Box<Rc<[crate::scrolling::sliver_layer::SliverLayerPlacement]>>>,
    /// Whether this node or a descendant still has [`DirtyFlags::PAINT`].
    /// Derived from `dirty`: paint invalidation sets it on the node and its
    /// ancestors, and the paint pass clears it once the subtree is clean, so
    /// paint skips every subtree without it.
    pub(crate) subtree_needs_paint: bool,
    /// Semantic invalidation recorded on this node since the last semantics
    /// pass.
    pub(crate) semantics_dirty: SemanticsDirty,
    /// Whether this node or a descendant carries `semantics_dirty`. Marking
    /// sets it on the node and its ancestors, and the semantics pass enters
    /// only marked subtrees, keeping every other subtree's retained nodes.
    pub(crate) subtree_needs_semantics: bool,
    /// The semantics pass after which `semantics_dirty` was last marked. A
    /// pass may consume a subtree without visiting it (a merged inline child,
    /// a hidden stack slot), leaving marks from an earlier pass behind; only
    /// marks from the current pass vouch that the ancestors are marked too.
    pub(crate) semantics_mark_pass: u32,
    /// The element that owns this node. Set once the element is created;
    /// read through `WidgetTree::element_for_render`, which also checks
    /// that the element still renders here.
    pub(crate) element: Option<ElementId>,
    pub(crate) object: RenderObjectPayload,
    /// Spatial index over a large layout's children for hit testing, built
    /// on the first hit after its children change.
    pub(crate) hit_index: std::cell::OnceCell<Box<crate::tree::hit_index::ChildHitIndex>>,
    /// Set when an intrinsic, dry-layout or dry-baseline probe read this
    /// node since its layout was last invalidated. Someone above may then
    /// depend on more than its size, so it cannot bound a relayout
    /// (Flutter's `RenderBox.markNeedsLayout` with non-empty caches).
    pub(crate) measured: std::cell::Cell<bool>,
    /// The `WidgetTree::marked_paths` period in which a layout request from
    /// here found nothing left to mark on its way to the top.
    pub(crate) marked_path: u32,
    /// Last successful application RenderBox parent layout, including baseline queries.
    pub(crate) parent_reads: crate::render_box::ChildReads,
}

/// How much of a render node's semantics may have changed, as a set of
/// independent marks. [`Self::Node`], [`Self::Subtree`] and [`Self::Bounds`]
/// are the marks callers record; the pass reads them and the descendant
/// content mark that marking maintains on ancestors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SemanticsDirty(u8);

#[expect(
    non_upper_case_globals,
    reason = "bit-flag constants read as enum-like variant names"
)]
impl SemanticsDirty {
    pub(crate) const Clean: Self = Self(0);
    /// The node's own semantic node: its state, actions or size.
    pub(crate) const Node: Self = Self(1);
    /// Only bounds changed: every semantic bound at or below the node may
    /// have moved or resized, while no node's role, text, state or actions
    /// changed because of it.
    pub(crate) const Bounds: Self = Self(2);
    /// Everything below the node as well, because its configuration or
    /// placement changed in a way descendants inherit (a new child list, a
    /// replaced widget).
    pub(crate) const Subtree: Self = Self(4);
    /// Set on ancestors of a node marked `Subtree`: a semantic node may
    /// have appeared, disappeared or moved below them, so their child lists
    /// are collected again.
    const DescendantContent: Self = Self(8);
    /// The node's child list changed: the node and the semantic owners
    /// above it collect their child lists again, and children that are
    /// still in the list keep their retained nodes. Children new to the
    /// list are marked [`Self::Subtree`] on their own.
    pub(crate) const Children: Self = Self(Self::Node.0 | Self::DescendantContent.0);
    /// Only the node's own bounds changed (it was laid out at a new size);
    /// nothing below it moved.
    pub(crate) const OwnBounds: Self = Self(16);
    /// A descendant moved or resized; a traversal list may need reordering.
    pub(crate) const DescendantBounds: Self = Self(32);

    #[must_use]
    pub(crate) const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    const fn has(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// Whether this node's own content, or its whole subtree, is stale.
    pub(crate) const fn own_content(self) -> bool {
        self.has(Self::Node) || self.has(Self::Subtree)
    }

    pub(crate) const fn subtree_content(self) -> bool {
        self.has(Self::Subtree)
    }

    /// Whether every bound at or below the node may have changed.
    pub(crate) const fn bounds_below(self) -> bool {
        self.has(Self::Bounds)
    }

    /// Whether the node's own bounds may have changed.
    pub(crate) const fn own_bounds(self) -> bool {
        self.has(Self::Bounds) || self.has(Self::OwnBounds)
    }

    /// Whether content below the node, as well as the node itself, is stale.
    pub(crate) const fn any_content(self) -> bool {
        self.own_content() || self.has(Self::DescendantContent)
    }

    /// Whether marking an ancestor with `self` as the descendant's scope
    /// needs to record content on it. A `Node` mark rewrites one retained
    /// node in place: its role and its place in the graph come from its
    /// widget, and a replaced widget is marked `Subtree`. A `Children` mark
    /// changes which nodes sit below the ancestors.
    pub(crate) const fn is_content_scope(self) -> bool {
        self.has(Self::Subtree) || self.has(Self::DescendantContent)
    }

    pub(crate) const fn with_descendant_content(self) -> Self {
        self.union(Self::DescendantContent)
    }

    pub(crate) const fn has_descendant_content(self) -> bool {
        self.has(Self::DescendantContent)
    }

    pub(crate) const fn has_descendant_bounds(self) -> bool {
        self.has(Self::DescendantBounds)
    }
}

// Field-style geometry access keeps layout code readable without re-exposing
// feature state through the common shell.
impl Deref for RenderNode {
    type Target = RenderGeometry;

    fn deref(&self) -> &Self::Target {
        &self.geometry
    }
}

impl DerefMut for RenderNode {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.geometry
    }
}

impl RenderNode {
    pub(crate) fn participates_in_paint(&self) -> bool {
        !self.parked && !self.sliver_cache_only
    }

    pub(crate) fn sliver_scope_hides_paint(&self) -> bool {
        self.parent_sliver_layers
            .as_ref()
            .is_some_and(|scopes| scopes.iter().any(|scope| scope.hides_paint()))
    }

    pub(crate) fn feature_matches_kind(&self) -> bool {
        self.object.feature.class() == RenderFeatureState::class_for(self.object.kind())
    }

    pub(crate) fn feature_class_names(&self) -> (&'static str, &'static str) {
        (
            RenderFeatureState::class_for(self.object.kind()).name(),
            self.object.feature.class().name(),
        )
    }

    /// The child a proxy box takes its geometry from: its only one, except
    /// that a custom paint also has semantic regions.
    pub(crate) fn proxied_child(&self) -> Option<RenderObjectId> {
        let slot = match self.object.kind() {
            RenderKind::CustomPaint { child, .. } => usize::from((*child)?),
            _ => 0,
        };
        self.children.get(slot).copied()
    }

    pub(crate) fn flow_paint_order(&self) -> Option<&[RenderObjectId]> {
        match &self.object.feature {
            RenderFeatureState::Flow(order) => Some(&order.children),
            _ => None,
        }
    }

    pub(crate) fn ordered_paint_children(&self) -> Option<&[RenderObjectId]> {
        match &self.object.feature {
            RenderFeatureState::Flow(order) | RenderFeatureState::Slotted(order) => {
                Some(&order.children)
            }
            _ => None,
        }
    }

    pub(crate) fn inline_visible_children(&self) -> Option<&[RenderObjectId]> {
        match &self.object.feature {
            RenderFeatureState::Text(state) => state
                .paragraph_extras
                .as_ref()?
                .inline_visible_children
                .as_deref(),
            RenderFeatureState::TextField(state) => state
                .text
                .paragraph_extras
                .as_ref()?
                .inline_visible_children
                .as_deref(),
            _ => None,
        }
    }

    pub(crate) fn set_inline_visible_children(&mut self, visible: Option<Box<[RenderObjectId]>>) {
        match &mut self.object.feature {
            RenderFeatureState::Text(state) => state.set_inline_visible_children(visible),
            RenderFeatureState::TextField(state) => state.text.set_inline_visible_children(visible),
            _ => {}
        }
    }

    /// Ordinary paragraphs expose the same baseline for either policy.
    /// A render with distinct metrics never substitutes its alphabetic
    /// value for an unavailable ideographic one.
    pub(crate) fn selected_baseline(&self, policy: incular_text::TextBaseline) -> Option<f32> {
        if policy == incular_text::TextBaseline::Ideographic
            && let RenderFeatureState::BaselineMetrics(value) = &self.object.feature
        {
            return *value;
        }
        self.baseline
    }

    pub(crate) fn shifted_baseline_metrics(&self, dy: f32) -> (Option<f32>, Option<f32>) {
        use incular_text::TextBaseline::{Alphabetic, Ideographic};
        (
            self.selected_baseline(Alphabetic).map(|value| value + dy),
            self.selected_baseline(Ideographic).map(|value| value + dy),
        )
    }

    pub(crate) fn set_baseline_metrics(
        &mut self,
        alphabetic: Option<f32>,
        ideographic: Option<f32>,
    ) {
        self.baseline = alphabetic;
        let RenderFeatureState::BaselineMetrics(value) = &mut self.object.feature else {
            unreachable!("separate baseline values need the baseline-metrics feature");
        };
        *value = ideographic;
    }

    pub(crate) fn text_layout(&self) -> Option<&Arc<TextLayout>> {
        match &self.object.feature {
            RenderFeatureState::Text(state) => state.layout.as_ref(),
            RenderFeatureState::SelectableText(state) => state.text.layout.as_ref(),
            RenderFeatureState::TextField(state) => state.text.layout.as_ref(),
            _ => None,
        }
    }

    pub(crate) fn text_layout_cloned(&self) -> Option<Arc<TextLayout>> {
        self.text_layout().cloned()
    }

    /// A text field's current layout, whole or per paragraph.
    pub(crate) fn field_layout(&self) -> Option<FieldLayout> {
        let RenderFeatureState::TextField(state) = &self.object.feature else {
            return None;
        };
        match &state.document {
            Some(document) => Some(FieldLayout::Paragraphs(document.clone())),
            None => state.text.layout.clone().map(|layout| {
                FieldLayout::Whole(
                    layout,
                    state
                        .password_echo
                        .as_ref()
                        .and_then(|echo| echo.laid_out.clone()),
                )
            }),
        }
    }

    pub(crate) fn set_text_layout(&mut self, layout: Arc<TextLayout>) {
        match &mut self.object.feature {
            RenderFeatureState::Text(state) => state.layout = Some(layout),
            RenderFeatureState::SelectableText(state) => state.text.layout = Some(layout),
            RenderFeatureState::TextField(state) => state.text.layout = Some(layout),
            _ => debug_assert!(false, "text layout assigned to non-text render object"),
        }
    }

    pub(crate) fn set_fixed_text_alignment_width(&mut self, width: Option<f32>) {
        if let RenderFeatureState::Text(state) = &mut self.object.feature {
            state.fixed_alignment_width = width;
        }
    }

    pub(crate) fn button_state(&self) -> Option<&RenderButtonState> {
        match &self.object.feature {
            RenderFeatureState::Button(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn button_state_mut(&mut self) -> Option<&mut RenderButtonState> {
        match &mut self.object.feature {
            RenderFeatureState::Button(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn selectable_text_state(&self) -> Option<&RenderSelectableTextState> {
        match &self.object.feature {
            RenderFeatureState::SelectableText(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn selectable_text_state_mut(&mut self) -> Option<&mut RenderSelectableTextState> {
        match &mut self.object.feature {
            RenderFeatureState::SelectableText(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn text_field_state(&self) -> Option<&RenderTextFieldState> {
        match &self.object.feature {
            RenderFeatureState::TextField(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn text_field_state_mut(&mut self) -> Option<&mut RenderTextFieldState> {
        match &mut self.object.feature {
            RenderFeatureState::TextField(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn raw_scrollbar_state_mut(&mut self) -> Option<&mut RenderRawScrollbarState> {
        match &mut self.object.feature {
            RenderFeatureState::RawScrollbar(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn raw_scrollbar_state(&self) -> Option<&RenderRawScrollbarState> {
        match &self.object.feature {
            RenderFeatureState::RawScrollbar(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn scroll_state(&self) -> Option<&RenderScrollState> {
        match &self.object.feature {
            RenderFeatureState::Scroll(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn scroll_state_mut(&mut self) -> Option<&mut RenderScrollState> {
        match &mut self.object.feature {
            RenderFeatureState::Scroll(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn wheel_state(&self) -> Option<&RenderWheelState> {
        match &self.object.feature {
            RenderFeatureState::Wheel(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn wheel_state_mut(&mut self) -> Option<&mut RenderWheelState> {
        match &mut self.object.feature {
            RenderFeatureState::Wheel(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn draggable_sheet_state(&self) -> Option<&RenderDraggableSheetState> {
        match &self.object.feature {
            RenderFeatureState::DraggableSheet(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn draggable_sheet_state_mut(&mut self) -> Option<&mut RenderDraggableSheetState> {
        match &mut self.object.feature {
            RenderFeatureState::DraggableSheet(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn two_dimensional_state(&self) -> Option<&RenderTwoDimensionalState> {
        match &self.object.feature {
            RenderFeatureState::TwoDimensional(state) => Some(state),
            _ => None,
        }
    }

    pub(crate) fn two_dimensional_state_mut(&mut self) -> Option<&mut RenderTwoDimensionalState> {
        match &mut self.object.feature {
            RenderFeatureState::TwoDimensional(state) => Some(state),
            _ => None,
        }
    }
}

// Architecture regression guard. The legacy `RenderObject` at e7590b1 was
// measured at 968 bytes on x86_64 MSVC. The typed representation is 768 bytes
// on that same toolchain. Keep enough headroom for harmless alignment changes
// while preventing feature work from rebuilding the old one-field-per-feature
// state bag. This is a compile-time invariant rather than test-only code so it
// is enforced by every normal build (and complies with Incular's test-placement
// policy).
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<RenderNode>() <= 576);
    assert!(std::mem::size_of::<RenderFeatureState>() <= 24);
};
