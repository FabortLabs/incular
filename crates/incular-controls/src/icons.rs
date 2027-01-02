//! Small retained vector icon set used by controls. This is intentionally not
//! an icon-font or a general-purpose icon catalogue.

use incular_core::{Color, Offset, Rect, Size};
use incular_widgets::{Icon, Widget};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlIcon {
    Check,
    Close,
    Plus,
    Minus,
    ChevronDown,
    ChevronUp,
    ChevronLeft,
    ChevronRight,
    /// Points back: left, or right in right-to-left text.
    ChevronStart,
    /// Points forward: right, or left in right-to-left text.
    ChevronEnd,
    /// The filled triangle of a drop-down button.
    DropDown,
}

impl ControlIcon {
    #[must_use]
    pub fn path(self) -> std::sync::Arc<incular_rendering::Path> {
        match self {
            Self::Check => incular_widgets::internal::icons::check(),
            Self::Close => incular_widgets::internal::icons::close(),
            Self::Plus => incular_widgets::internal::icons::plus(),
            Self::Minus => incular_widgets::internal::icons::minus(),
            Self::ChevronDown => incular_widgets::internal::icons::chevron_down(),
            Self::ChevronUp => incular_widgets::internal::icons::chevron_up(),
            Self::ChevronLeft | Self::ChevronStart => {
                incular_widgets::internal::icons::chevron_left()
            }
            Self::ChevronRight | Self::ChevronEnd => {
                incular_widgets::internal::icons::chevron_right()
            }
            Self::DropDown => incular_widgets::internal::icons::drop_down(),
        }
    }

    /// The icon with the padding its 24-unit grid leaves around it. It takes
    /// its size and color from the nearest `IconTheme` unless it is given
    /// its own.
    #[must_use]
    pub fn icon(self) -> Icon {
        Icon::new(self.path())
            .view_box(Rect::from_origin_size(Offset::ZERO, Size::new(24., 24.)))
            .match_text_direction(matches!(self, Self::ChevronStart | Self::ChevronEnd))
    }

    #[must_use]
    pub fn widget(self, size: f32, color: Color) -> Widget {
        self.icon().size(size).brush(color).into()
    }
}

impl From<ControlIcon> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ControlIcon) -> Self {
        value.widget(16., Color::WHITE)
    }
}
