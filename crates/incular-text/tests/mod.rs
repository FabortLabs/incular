//! Integration tests of `incular-text`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "app_fonts.rs"]
mod app_fonts;
#[path = "boundary.rs"]
mod boundary;
#[path = "cache_byte_budget.rs"]
mod cache_byte_budget;
#[path = "cache_key_memory.rs"]
mod cache_key_memory;
#[path = "caret_opacity.rs"]
mod caret_opacity;
#[path = "complex_scripts.rs"]
mod complex_scripts;
#[path = "document_layout.rs"]
mod document_layout;
#[path = "document_version_memory.rs"]
mod document_version_memory;
#[path = "editing.rs"]
mod editing;
#[path = "editing_copies.rs"]
mod editing_copies;
#[path = "engine.rs"]
mod engine;
#[path = "ephemeral_layout.rs"]
mod ephemeral_layout;
#[path = "flutter350_composing_range_validity.rs"]
mod flutter350_composing_range_validity;
#[path = "flutter350_composing_selection_boundaries.rs"]
mod flutter350_composing_selection_boundaries;
#[path = "flutter350_engine_text_style.rs"]
mod flutter350_engine_text_style;
#[path = "flutter350_font_loader.rs"]
mod flutter350_font_loader;
#[path = "flutter350_icon_data_diagnostics.rs"]
mod flutter350_icon_data_diagnostics;
#[path = "flutter350_localized_glyphs.rs"]
mod flutter350_localized_glyphs;
#[path = "flutter350_package_fonts.rs"]
mod flutter350_package_fonts;
#[path = "flutter350_package_replacement.rs"]
mod flutter350_package_replacement;
#[path = "flutter350_selection_identity.rs"]
mod flutter350_selection_identity;
#[path = "flutter350_services_text_delta_parity.rs"]
mod flutter350_services_text_delta_parity;
#[path = "flutter350_services_text_state_parity.rs"]
mod flutter350_services_text_state_parity;
#[path = "flutter350_strut_diagnostics.rs"]
mod flutter350_strut_diagnostics;
#[path = "flutter350_system_font_rediscovery.rs"]
mod flutter350_system_font_rediscovery;
#[path = "flutter350_text_boundaries.rs"]
mod flutter350_text_boundaries;
#[path = "flutter350_text_painter.rs"]
mod flutter350_text_painter;
#[path = "flutter350_text_painter_bidi.rs"]
mod flutter350_text_painter_bidi;
#[path = "flutter350_text_replacement_boundaries.rs"]
mod flutter350_text_replacement_boundaries;
#[path = "flutter350_text_scaler.rs"]
mod flutter350_text_scaler;
#[path = "flutter350_text_span.rs"]
mod flutter350_text_span;
#[path = "flutter350_text_span_diagnostics.rs"]
mod flutter350_text_span_diagnostics;
#[path = "flutter350_text_style_contracts.rs"]
mod flutter350_text_style_contracts;
#[path = "flutter350_text_style_diagnostics.rs"]
mod flutter350_text_style_diagnostics;
#[path = "flutter350_text_style_hash.rs"]
mod flutter350_text_style_hash;
#[path = "flutter350_unlimited_ellipsis.rs"]
mod flutter350_unlimited_ellipsis;
#[path = "flutter350_wire_text_delta.rs"]
mod flutter350_wire_text_delta;
#[path = "flutter_word_spacing.rs"]
mod flutter_word_spacing;
#[path = "font_variations.rs"]
mod font_variations;
#[path = "grapheme_selection.rs"]
mod grapheme_selection;
#[path = "height_behavior.rs"]
mod height_behavior;
#[path = "inline_placeholders.rs"]
mod inline_placeholders;
#[path = "label_memory.rs"]
mod label_memory;
#[path = "lookup_allocations.rs"]
mod lookup_allocations;
#[path = "paragraph_direction.rs"]
mod paragraph_direction;
#[path = "rewrap_widths.rs"]
mod rewrap_widths;
#[path = "rich_runs.rs"]
mod rich_runs;
#[path = "selection_spans.rs"]
mod selection_spans;
#[path = "shared_shaping.rs"]
mod shared_shaping;
#[path = "spans.rs"]
mod spans;
#[path = "style.rs"]
mod style;
#[path = "style_default_allocations.rs"]
mod style_default_allocations;
#[path = "symbol_fallback.rs"]
mod symbol_fallback;
#[path = "text_style_apply.rs"]
mod text_style_apply;
#[path = "text_style_nullable_tween.rs"]
mod text_style_nullable_tween;
#[path = "translation_geometry.rs"]
mod translation_geometry;
