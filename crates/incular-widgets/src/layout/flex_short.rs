//! Short spellings of the axis settings that most rows and columns use.

use incular_config::{CrossAxisAlignment, MainAxisAlignment, MainAxisSize};

use super::{Column, Flex, Row};

macro_rules! short_axis_settings {
    ($($flex:ident),+) => {$(
        impl $flex {
            /// Shrinks to the children along the main axis:
            /// `main_axis_size(MainAxisSize::Min)`.
            #[must_use]
            pub fn main_min(self) -> Self {
                self.main_axis_size(MainAxisSize::Min)
            }

            /// `main_axis_alignment(MainAxisAlignment::Center)`.
            #[must_use]
            pub fn main_center(self) -> Self {
                self.main_axis_alignment(MainAxisAlignment::Center)
            }

            /// `main_axis_alignment(MainAxisAlignment::End)`.
            #[must_use]
            pub fn main_end(self) -> Self {
                self.main_axis_alignment(MainAxisAlignment::End)
            }

            /// `main_axis_alignment(MainAxisAlignment::SpaceBetween)`.
            #[must_use]
            pub fn main_between(self) -> Self {
                self.main_axis_alignment(MainAxisAlignment::SpaceBetween)
            }

            /// `cross_axis_alignment(CrossAxisAlignment::Start)`.
            #[must_use]
            pub fn cross_start(self) -> Self {
                self.cross_axis_alignment(CrossAxisAlignment::Start)
            }

            /// `cross_axis_alignment(CrossAxisAlignment::End)`.
            #[must_use]
            pub fn cross_end(self) -> Self {
                self.cross_axis_alignment(CrossAxisAlignment::End)
            }

            /// `cross_axis_alignment(CrossAxisAlignment::Stretch)`.
            #[must_use]
            pub fn cross_stretch(self) -> Self {
                self.cross_axis_alignment(CrossAxisAlignment::Stretch)
            }
        }
    )+};
}

short_axis_settings!(Row, Column, Flex);
