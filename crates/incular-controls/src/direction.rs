//! The reading direction that controls follow.

use incular_config::TextDirection;
use incular_widgets::{BuildContext, Directionality};

/// The direction around `context`. Controls also work without one, where they
/// read from left to right.
pub(crate) fn text_direction(context: &BuildContext<'_>) -> TextDirection {
    Directionality::maybe_of(context).unwrap_or_default()
}
