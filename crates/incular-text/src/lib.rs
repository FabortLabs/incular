//! Renderer-independent text primitives and cached logical text layout.
//!
//! The public surface is split into small modules so consumers can use the
//! text model (`spans`), editor state (`editing`), and shaping engine
//! independently. Existing font/layout exports remain available at the crate
//! root for backwards compatibility.
mod boundary;
mod decoration_metrics;
#[doc(hidden)]
pub use decoration_metrics::TextDecorationFontMetrics;
mod editing;
mod flutter_editing_delta;
mod font_loader;
mod glyph_outline;
#[doc(hidden)]
pub use glyph_outline::glyph_outline;
mod spans;
mod style;
mod text_painter;
pub use text_painter::{
    BoxHeightStyle, BoxWidthStyle, Hyphens, ParagraphCaretContext, PlaceholderDimensions,
    TextPainter, TextPainterBox, TextPainterError, TextPainterLine, TextPainterPaint,
    TextPainterPosition, TextPainterPositionError,
};
#[cfg(incular_host_segmentation)]
mod host_segmentation;
// Bundled dictionaries replace the platform's segmenter, but a dependency
// cannot be dropped by enabling a feature, so it stays linked and unused there.
#[cfg(all(target_vendor = "apple", feature = "bundled-dictionaries"))]
use objc2_core_foundation as _;
#[cfg(all(target_os = "windows", feature = "bundled-dictionaries"))]
use windows_sys as _;
#[cfg(all(target_os = "android", feature = "bundled-dictionaries"))]
use {jni_sys as _, ndk_context as _};

pub use boundary::{
    LineBoundary, TextBoundaryKind, accessibility_word_cursor, accessibility_word_starts,
    grapheme_ends, is_layout_whitespace, set_word_segmenter, word_boundary_at,
};
pub use editing::{
    ComposingRange, EditableText, EditingSnapshot, FlutterTextEditingValue, FlutterTextSelection,
    FocusedSelectionLease, InvalidTextDeltaRange, SelectionChangedCause, TextAffinity,
    TextEditingController, TextEditingDelta, TextEditingSubscription, TextEditingValue, TextField,
    TextRange, TextSelection, byte_offset_at_utf16_boundary, grapheme_count, project_flutter_caret,
    project_flutter_selection,
};
pub use flutter_editing_delta::{FlutterTextDeltaError, FlutterTextEdit, FlutterTextEditingDelta};
pub use font_loader::{FontLoader, FontLoaderError};
pub use spans::{
    CombinedInlineSpanSemantics, InlineSpan, InlineSpanComparison, InlineSpanRef,
    InlineSpanSemanticsInformation, InlineSpanStringAttribute, InvalidUtf16Span, PlainTextOptions,
    RichText, StyledTextRun, Text, TextSpan, TextSpanGesture, TextSpanGestureKind, TextSpanMouse,
    TextSpanVisitor, WidgetSpan, WidgetSpanAlignment, combine_inline_span_semantics,
};
pub use style::{
    FontFamily, FontFeature, FontStyle, FontVariation, FontWeight, IconData, IconDataProperty,
    LineHeight, ParagraphStyle, ParagraphStyleOptions, StrutStyle, TextAlign, TextBaseline,
    TextDecoration, TextDecorationStyle, TextForegroundBlend, TextForegroundPaintError,
    TextHeightBehavior, TextLeadingDistribution, TextMetricAdjustment, TextOverflow, TextRunStyle,
    TextScaleBoundsError, TextScaler, TextScalerKind, TextShadow, TextStyle, TextStyleApply,
    TextWidthBasis, lerp_font_variations,
};

mod engine;
mod rope;
pub use engine::{
    FontId, FontRunDebug, TextBackgroundRect, TextCaretPosition, TextClusterSpan, TextColorRun,
    TextDiagnostics, TextDocumentLayout, TextEngine, TextIntrinsicWidths, TextLayout,
    TextLayoutOptions, TextLine, TextMetrics, TextPlaceholder, TextPlaceholderBox, TextStrut,
    forget_missing_characters, register_app_font, register_application_font,
    register_application_font_as, register_default_font, set_missing_characters_listener,
    set_system_fonts_enabled, take_missing_characters,
};
mod geometry;
pub use geometry::{LineSelectionReader, TextGeometry, TextLineRef, TextLines};
