//! Typography values shared by plain and rich text.

mod fonts;
mod icons;
mod paragraph;
mod run_style;
mod text;
mod text_style;

pub use fonts::{FontFamily, FontFeature, FontVariation, FontWeight, lerp_font_variations};
pub use icons::{IconData, IconDataProperty};
pub use paragraph::{ParagraphStyle, ParagraphStyleOptions};
pub use run_style::TextRunStyle;
pub use text::{
    FontStyle, LineHeight, StrutStyle, TextAlign, TextBaseline, TextDecoration,
    TextDecorationStyle, TextHeightBehavior, TextLeadingDistribution, TextOverflow,
    TextScaleBoundsError, TextScaler, TextScalerKind, TextShadow, TextWidthBasis,
};
pub use text_style::{
    TextForegroundBlend, TextForegroundPaintError, TextMetricAdjustment, TextStyle, TextStyleApply,
};
