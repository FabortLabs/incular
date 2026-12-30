//! Specialized utility widgets built from the basic layout primitives.

use incular_config::{Constraints, MainAxisAlignment, TextDirection, VerticalDirection};
use incular_core::{Offset, Size};
use typed_builder::TypedBuilder;

use crate::Widget;

/// Wraps a child subtree with an explicit retained key.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct KeyedSubtree {
    #[builder(setter(into))]
    key: crate::tree::Key,
    #[builder(setter(into))]
    child: Widget,
}

impl KeyedSubtree {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(key: impl Into<crate::tree::Key>, child: impl Into<Widget>) -> Self {
        Self {
            key: key.into(),
            child: child.into(),
        }
    }

    /// Gives each item without a key one from its position, counted from
    /// `base_index`, so that no two items share a key.
    #[must_use]
    pub fn ensure_unique_keys(
        items: impl IntoIterator<Item = Widget>,
        base_index: u64,
    ) -> Vec<Widget> {
        items
            .into_iter()
            .zip(base_index..)
            .map(|(item, index)| match item.key() {
                Some(_) => item,
                None => item.with_key(index),
            })
            .collect()
    }
}

impl From<KeyedSubtree> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: KeyedSubtree) -> Self {
        let mut child = value.child;
        if child.key().is_none() {
            child.set_key(Some(value.key));
            return child;
        }
        // Keep both keys without a dynamic builder: this child's descriptor
        // is already known before layout.
        Widget::with_separate_identity(child).with_key(value.key)
    }
}

/// A cell in a Table widget.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct TableCell {
    #[builder(default, setter(strip_option))]
    vertical_alignment: Option<incular_layout::TableCellVerticalAlignment>,
    #[builder(setter(into))]
    child: Widget,
}

impl TableCell {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            vertical_alignment: None,
            child: child.into(),
        }
    }

    /// Replaces the table's vertical alignment for this cell.
    #[must_use]
    pub fn vertical_alignment(
        mut self,
        alignment: incular_layout::TableCellVerticalAlignment,
    ) -> Self {
        self.vertical_alignment = Some(alignment);
        self
    }
}

impl From<TableCell> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: TableCell) -> Self {
        use crate::tree::{ChildLayoutMode, WidgetKind};

        let explicit = crate::ExplicitSemantics::new(incular_semantics::Role::Cell);
        let child = value.child;
        let simple_text =
            matches!(child.kind(), WidgetKind::Text { .. }) && !child.has_explicit_semantics();
        let wrapper = Widget::from_kind(WidgetKind::ProxyLayout {
            mode: ChildLayoutMode::TableCell(value.vertical_alignment),
            child: Some(child),
        })
        .semantics(explicit);
        // A plain Text supplies the cell's label, while interactive
        // content and explicit descendant roles retain their own nodes.
        if simple_text {
            wrapper.merge_semantics()
        } else {
            wrapper
        }
    }
}

/// Horizontal alignment of children when an [`OverflowBar`] forms a column.
///
/// This is the same logical Start, End, and Center set as Wrap, preserving
/// compatibility with callers that used `WrapCrossAlignment`.
pub use incular_config::WrapCrossAlignment as OverflowBarAlignment;

/// Lays out children in one centered row, or one column if the row would not fit.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct OverflowBar {
    #[builder(default = 0.0)]
    spacing: f32,
    #[builder(default = 0.0)]
    overflow_spacing: f32,
    #[builder(default = incular_config::WrapCrossAlignment::Start)]
    overflow_alignment: OverflowBarAlignment,
    #[builder(default, setter(strip_option))]
    alignment: Option<MainAxisAlignment>,
    #[builder(default)]
    overflow_direction: VerticalDirection,
    #[builder(default, setter(strip_option))]
    text_direction: Option<TextDirection>,
    #[builder(
        default = Vec::new(),
        setter(transform = |children: impl IntoIterator<Item = impl Into<Widget>>| {
            children.into_iter().map(Into::into).collect::<Vec<Widget>>()
        })
    )]
    pub(super) children: Vec<Widget>,
}

impl Default for OverflowBar {
    fn default() -> Self {
        Self::new(Vec::<Widget>::new())
    }
}

impl OverflowBar {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(children: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        Self {
            spacing: 0.0,
            overflow_spacing: 0.0,
            overflow_alignment: OverflowBarAlignment::Start,
            alignment: None,
            overflow_direction: VerticalDirection::Down,
            text_direction: None,
            children: crate::util::widgets(children),
        }
    }

    #[must_use]
    pub fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    #[must_use]
    pub fn overflow_spacing(mut self, spacing: f32) -> Self {
        self.overflow_spacing = spacing;
        self
    }

    #[must_use]
    pub fn overflow_alignment(mut self, alignment: OverflowBarAlignment) -> Self {
        self.overflow_alignment = alignment;
        self
    }

    /// Expands the horizontal layout to the available width and distributes its children.
    #[must_use]
    pub fn alignment(mut self, alignment: MainAxisAlignment) -> Self {
        self.alignment = Some(alignment);
        self
    }

    #[must_use]
    pub fn overflow_direction(mut self, direction: VerticalDirection) -> Self {
        self.overflow_direction = direction;
        self
    }

    #[must_use]
    pub fn text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = Some(direction);
        self
    }
}

impl From<OverflowBar> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: OverflowBar) -> Self {
        Widget::from_kind(crate::tree::WidgetKind::OverflowBar {
            spacing: value.spacing,
            overflow_spacing: value.overflow_spacing,
            overflow_alignment: value.overflow_alignment,
            alignment: value.alignment,
            overflow_direction: value.overflow_direction,
            text_direction: value.text_direction,
            children: value.children,
        })
    }
}

/// App bar navigation toolbar with leading, middle, and trailing slots.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct NavigationToolbar {
    #[builder(default, setter(strip_option, into))]
    leading: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    middle: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    trailing: Option<Widget>,
    #[builder(default = true)]
    center_middle: bool,
    #[builder(default = 16.0)]
    middle_spacing: f32,
}

impl Default for NavigationToolbar {
    fn default() -> Self {
        Self::new()
    }
}

impl NavigationToolbar {
    #[must_use]
    pub fn new() -> Self {
        Self {
            leading: None,
            middle: None,
            trailing: None,
            center_middle: true,
            middle_spacing: 16.0,
        }
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn leading(mut self, widget: impl Into<Widget>) -> Self {
        self.leading = Some(widget.into());
        self
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn middle(mut self, widget: impl Into<Widget>) -> Self {
        self.middle = Some(widget.into());
        self
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn trailing(mut self, widget: impl Into<Widget>) -> Self {
        self.trailing = Some(widget.into());
        self
    }

    #[must_use]
    pub fn center_middle(mut self, center: bool) -> Self {
        self.center_middle = center;
        self
    }
}

impl From<NavigationToolbar> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: NavigationToolbar) -> Self {
        crate::Builder::new(move |context| {
            let delegate = ToolbarLayout {
                center_middle: value.center_middle,
                middle_spacing: value.middle_spacing,
                text_direction: context.text_direction().unwrap_or(TextDirection::Ltr),
            };
            let children = [
                (ToolbarLayout::LEADING, &value.leading),
                (ToolbarLayout::MIDDLE, &value.middle),
                (ToolbarLayout::TRAILING, &value.trailing),
            ]
            .into_iter()
            .filter_map(|(id, child)| Some(crate::LayoutId::new(id, child.clone()?)));
            crate::CustomMultiChildLayout::new(delegate, children).into()
        })
        .into()
    }
}

/// Flutter's `_ToolbarLayout`: leading fills the bar's height at the start
/// edge, trailing is centered vertically at the end edge, and the middle is
/// centered in the bar (or follows leading) without overlapping either.
#[derive(PartialEq)]
struct ToolbarLayout {
    center_middle: bool,
    middle_spacing: f32,
    text_direction: TextDirection,
}

impl ToolbarLayout {
    const LEADING: &str = "leading";
    const MIDDLE: &str = "middle";
    const TRAILING: &str = "trailing";
}

impl crate::MultiChildLayoutDelegate for ToolbarLayout {
    fn perform_layout(&self, size: Size, children: &mut crate::MultiChildLayoutContext<'_>) {
        let rtl = self.text_direction == TextDirection::Rtl;
        let loose = Constraints::loose(size);
        let mut leading_width = 0.0;
        let mut trailing_width = 0.0;
        if children.has_child(Self::LEADING) {
            let constraints = Constraints::new(0.0, size.width, size.height, size.height);
            leading_width = children.layout_child(Self::LEADING, constraints).width;
            let x = if rtl { size.width - leading_width } else { 0.0 };
            children.position_child(Self::LEADING, Offset::new(x, 0.0));
        }
        if children.has_child(Self::TRAILING) {
            let trailing = children.layout_child(Self::TRAILING, loose);
            trailing_width = trailing.width;
            let x = if rtl {
                0.0
            } else {
                size.width - trailing_width
            };
            let y = (size.height - trailing.height) / 2.0;
            children.position_child(Self::TRAILING, Offset::new(x, y));
        }
        if children.has_child(Self::MIDDLE) {
            let spacing = self.middle_spacing;
            let max_width = (size.width - leading_width - trailing_width - spacing * 2.0).max(0.0);
            let constraints = Constraints::new(0.0, max_width, 0.0, size.height);
            let middle = children.layout_child(Self::MIDDLE, constraints);
            let start_margin = leading_width + spacing;
            let mut start = start_margin;
            if self.center_middle {
                start = (size.width - middle.width) / 2.0;
                if start + middle.width > size.width - trailing_width {
                    start = size.width - trailing_width - middle.width - spacing;
                } else if start < start_margin {
                    start = start_margin;
                }
            }
            let x = if rtl {
                size.width - middle.width - start
            } else {
                start
            };
            let y = (size.height - middle.height) / 2.0;
            children.position_child(Self::MIDDLE, Offset::new(x, y));
        }
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self != old
    }
}
