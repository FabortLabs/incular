use crate::theme::ControlTheme;
use incular_config::EdgeInsets;
use incular_core::Color;
use incular_text::TextStyle;

/// The colors and text styles of a [`DataGrid`](super::DataGrid).
///
/// Cells cover each other where the header and frozen columns stay in place,
/// so the backgrounds must be opaque. `selection` may be translucent; it is
/// mixed with the background of the cell.
#[derive(Clone, Debug, PartialEq)]
pub struct DataGridStyle {
    pub background: Color,
    /// The background of every other row of a striped grid.
    pub alternate_background: Color,
    pub header_background: Color,
    pub grid_line: Color,
    pub selection: Color,
    /// The ring around the active cell, and the resize handle under a drag.
    pub focus: Color,
    pub error: Color,
    pub text: TextStyle,
    pub header_text: TextStyle,
    pub cell_padding: EdgeInsets,
}

impl DataGridStyle {
    #[must_use]
    pub fn from_theme(theme: &ControlTheme) -> Self {
        let colors = &theme.colors;
        Self {
            background: colors.surface,
            alternate_background: colors.background,
            header_background: colors.surface_variant,
            grid_line: colors.border,
            selection: colors.selection,
            focus: colors.accent,
            error: colors.error,
            text: theme.typography.body.clone().color(colors.foreground),
            header_text: theme
                .typography
                .body_emphasis
                .clone()
                .color(colors.foreground),
            cell_padding: EdgeInsets::symmetric(theme.density.padding().left, 0.0),
        }
    }
}

/// `top` painted over an opaque `bottom`.
pub(super) fn mix(bottom: Color, top: Color) -> Color {
    let alpha = u32::from(top.alpha);
    let channel = |bottom: u8, top: u8| {
        ((u32::from(top) * alpha + u32::from(bottom) * (255 - alpha) + 127) / 255) as u8
    };
    Color::rgba(
        channel(bottom.red, top.red),
        channel(bottom.green, top.green),
        channel(bottom.blue, top.blue),
        bottom.alpha,
    )
}
