use crate::theme::ControlTheme;
use incular_core::Color;
use incular_text::TextStyle;

/// The colors, text styles and sizes of a [`Chart`](super::Chart).
#[derive(Clone, Debug, PartialEq)]
pub struct ChartStyle {
    /// What the chart stands on. It separates marks that touch.
    pub surface: Color,
    /// The colors of the series, in order. A series past the last one takes
    /// `other`, because a repeated color would name two series.
    pub series: Vec<Color>,
    pub other: Color,
    pub grid_line: Color,
    /// The line that bars and areas stand on.
    pub baseline: Color,
    /// The line, or the band behind bars, at the value under the pointer.
    pub crosshair: Color,
    pub focus: Color,
    /// The labels of the axes and the legend.
    pub label: TextStyle,
    /// The values in the readout.
    pub value: TextStyle,
    pub readout_background: Color,
    pub readout_border: Color,
    pub line_width: f32,
    /// How far a scatter mark reaches from its middle.
    pub mark_radius: f32,
    pub max_bar_width: f32,
    pub bar_radius: f32,
}

/// Eight hues ordered so that neighbors stay apart with the common kinds of
/// color blindness, chosen for a white surface.
const LIGHT: [Color; 8] = [
    Color::rgba(0x25, 0x7d, 0xe0, 255),
    Color::rgba(0xf4, 0x72, 0x30, 255),
    Color::rgba(0x00, 0xb8, 0x94, 255),
    Color::rgba(0xf2, 0xa6, 0x00, 255),
    Color::rgba(0xee, 0x7f, 0xac, 255),
    Color::rgba(0x00, 0x8a, 0x17, 255),
    Color::rgba(0x6a, 0x4c, 0xe2, 255),
    Color::rgba(0xec, 0x46, 0x47, 255),
];
/// The same hues for a dark surface.
const DARK: [Color; 8] = [
    Color::rgba(0x33, 0x8c, 0xed, 255),
    Color::rgba(0xe7, 0x66, 0x24, 255),
    Color::rgba(0x00, 0xa8, 0x88, 255),
    Color::rgba(0xd2, 0x8e, 0x05, 255),
    Color::rgba(0xe2, 0x4d, 0x8b, 255),
    Color::rgba(0x0a, 0xac, 0x23, 255),
    Color::rgba(0x98, 0x87, 0xef, 255),
    Color::rgba(0xeb, 0x62, 0x63, 255),
];

impl ChartStyle {
    #[must_use]
    pub fn from_theme(theme: &ControlTheme) -> Self {
        let colors = &theme.colors;
        let surface = colors.surface;
        let brightness = 0.299 * f32::from(surface.red)
            + 0.587 * f32::from(surface.green)
            + 0.114 * f32::from(surface.blue);
        Self {
            surface,
            series: if brightness < 128.0 { DARK } else { LIGHT }.to_vec(),
            other: colors.foreground_muted,
            grid_line: colors.border_subtle,
            baseline: colors.border_strong,
            crosshair: colors.border_strong,
            focus: colors.focus_ring,
            label: theme
                .typography
                .small
                .clone()
                .color(colors.foreground_muted),
            value: theme
                .typography
                .body_emphasis
                .clone()
                .color(colors.foreground),
            readout_background: colors.surface,
            readout_border: colors.border,
            line_width: 2.0,
            mark_radius: 4.0,
            max_bar_width: 24.0,
            bar_radius: 4.0,
        }
    }

    pub(super) fn series_color(&self, index: usize) -> Color {
        self.series.get(index).copied().unwrap_or(self.other)
    }
}
