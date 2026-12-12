//! Live editing formatters and selection/composition remapping.

use incular_config::TargetPlatform;
use incular_text::{
    FlutterTextEditingValue, FlutterTextSelection, TextEditingValue, TextRange, TextSelection,
    byte_offset_at_utf16_boundary,
};
use std::{ops::Range, rc::Rc};

/// A contract for formatting and validating live text edits.
pub trait TextInputFormatter {
    /// Formats an edit update from `old_value` to `new_value`.
    fn format_edit_update(
        &self,
        old_value: &TextEditingValue,
        new_value: &TextEditingValue,
    ) -> TextEditingValue;
}

impl<T: TextInputFormatter + ?Sized> TextInputFormatter for &T {
    fn format_edit_update(
        &self,
        old_value: &TextEditingValue,
        new_value: &TextEditingValue,
    ) -> TextEditingValue {
        (**self).format_edit_update(old_value, new_value)
    }
}

/// Formats user edits through a callback, receiving both unmodified values.
pub struct CallbackTextInputFormatter<F>(F);

impl<F> CallbackTextInputFormatter<F> {
    #[must_use]
    pub const fn new(callback: F) -> Self {
        Self(callback)
    }
}

impl<F> TextInputFormatter for CallbackTextInputFormatter<F>
where
    F: Fn(&TextEditingValue, &TextEditingValue) -> TextEditingValue,
{
    fn format_edit_update(
        &self,
        old_value: &TextEditingValue,
        new_value: &TextEditingValue,
    ) -> TextEditingValue {
        (self.0)(old_value, new_value)
    }
}

#[derive(Clone)]
enum FilterPattern {
    Scalar(Rc<dyn Fn(char) -> bool>),
    Literal(Rc<str>),
    Regex(Rc<regex::Regex>),
}

/// Replaces disallowed matches, or each gap between allowed matches.
/// Offsets remain UTF-8 bytes while equal-length replacement behavior is
/// defined in UTF-16 code units. Regex constructors use Rust regex syntax.
#[derive(Clone)]
pub struct FilteringTextInputFormatter {
    allow: bool,
    filter: FilterPattern,
    replacement: Option<Rc<str>>,
}

impl FilteringTextInputFormatter {
    fn new(allow: bool, filter: FilterPattern) -> Self {
        Self {
            allow,
            filter,
            replacement: None,
        }
    }

    #[must_use]
    pub fn allow(filter: impl Fn(char) -> bool + 'static) -> Self {
        Self::new(true, FilterPattern::Scalar(Rc::new(filter)))
    }

    #[must_use]
    pub fn deny(filter: impl Fn(char) -> bool + 'static) -> Self {
        Self::new(false, FilterPattern::Scalar(Rc::new(filter)))
    }

    /// Keeps each non-overlapping literal match and replaces everything between.
    #[must_use]
    pub fn allow_literal(pattern: impl Into<Rc<str>>) -> Self {
        Self::new(true, FilterPattern::Literal(pattern.into()))
    }

    /// Replaces each non-overlapping literal match.
    #[must_use]
    pub fn deny_literal(pattern: impl Into<Rc<str>>) -> Self {
        Self::new(false, FilterPattern::Literal(pattern.into()))
    }

    pub fn allow_regex(pattern: &str) -> Result<Self, regex::Error> {
        Ok(Self::new(
            true,
            FilterPattern::Regex(Rc::new(regex::Regex::new(pattern)?)),
        ))
    }

    pub fn deny_regex(pattern: &str) -> Result<Self, regex::Error> {
        Ok(Self::new(
            false,
            FilterPattern::Regex(Rc::new(regex::Regex::new(pattern)?)),
        ))
    }

    /// Sets the literal replacement text. The default is the empty string.
    #[must_use]
    pub fn replacement_string(mut self, replacement: impl Into<Rc<str>>) -> Self {
        let replacement = replacement.into();
        self.replacement = (!replacement.is_empty()).then_some(replacement);
        self
    }

    #[must_use]
    pub fn digits_only() -> Self {
        Self::allow(|c| c.is_ascii_digit())
    }

    #[must_use]
    pub fn single_line_formatter() -> Self {
        Self::deny(|c| c == '\n')
    }
}

impl TextInputFormatter for FilteringTextInputFormatter {
    fn format_edit_update(
        &self,
        _old_value: &TextEditingValue,
        new_value: &TextEditingValue,
    ) -> TextEditingValue {
        if let FilterPattern::Scalar(predicate) = &self.filter
            && self.replacement.is_none()
        {
            self.filter_scalars(new_value, predicate.as_ref())
        } else {
            self.filter_matches(new_value)
        }
    }
}

impl FilteringTextInputFormatter {
    fn filter_scalars(
        &self,
        new_value: &TextEditingValue,
        predicate: &dyn Fn(char) -> bool,
    ) -> TextEditingValue {
        let source = &new_value.text;
        let selection = new_value.selection.clamp_to(source);
        let composing = new_value
            .composing
            .filter(|range| range.is_valid())
            .map(|range| range.clamp_to(source));
        let mut filtered = String::new();
        let mut base = selection.base;
        let mut extent = selection.extent;
        let mut mapped_composing = composing;

        // Compare with the original endpoints, not the already-shifted ones.
        // After clamping, an endpoint either precedes a removed scalar or
        // follows it; it cannot land inside that scalar's UTF-8 bytes.
        for (offset, c) in source.char_indices() {
            if predicate(c) == self.allow {
                filtered.push(c);
                continue;
            }
            let width = c.len_utf8();
            if offset < selection.base {
                base -= width;
            }
            if offset < selection.extent {
                extent -= width;
            }
            if let Some((original, mapped)) = composing.zip(mapped_composing.as_mut()) {
                if offset < original.start {
                    mapped.start -= width;
                }
                if offset < original.end {
                    mapped.end -= width;
                }
            }
        }

        TextEditingValue {
            text: filtered,
            selection: TextSelection::new(base, extent),
            // Flutter reports a collapsed composing region as TextRange.empty.
            composing: mapped_composing.filter(|range| !range.is_empty()),
        }
    }

    fn filter_matches(&self, value: &TextEditingValue) -> TextEditingValue {
        let source = &value.text;
        let selection = value.selection.clamp_to(source);
        let composing = value
            .composing
            .filter(|range| range.is_valid())
            .map(|range| range.clamp_to(source));
        let original = [
            Some(selection.base),
            Some(selection.extent),
            composing.map(|range| range.start),
            composing.map(|range| range.end),
        ];
        let mut mapped = [None; 4];
        let mut output = String::with_capacity(source.len());
        let replacement = self.replacement.as_deref().unwrap_or_default();
        let replacement_units = replacement.encode_utf16().count();
        let process = |range: Range<usize>, banned: bool| {
            if range.is_empty() {
                return;
            }
            let old = &source[range.clone()];
            let start = output.len();
            let next = if banned { replacement } else { old };
            output.push_str(next);
            let mut same_units = None;
            for (original, mapped) in original.into_iter().zip(&mut mapped) {
                let Some(offset) = original else { continue };
                if mapped.is_some() || offset < range.start || offset > range.end {
                    continue;
                }
                *mapped = Some(if !banned {
                    start + offset - range.start
                } else if offset == range.start {
                    start
                } else if offset == range.end {
                    output.len()
                } else if *same_units
                    .get_or_insert_with(|| old.encode_utf16().count() == replacement_units)
                {
                    let relative = old[..offset - range.start].encode_utf16().count();
                    start + byte_offset_at_utf16_boundary(replacement, relative)
                } else {
                    output.len()
                });
            }
        };
        self.visit_filter_regions(source, process);
        let [base, extent, begin, end] = mapped;
        TextEditingValue {
            text: output,
            selection: TextSelection::new(base.unwrap_or(0), extent.unwrap_or(0)),
            composing: begin
                .zip(end)
                .map(|(begin, end)| TextRange::new(begin, end))
                .filter(|range| !range.is_empty()),
        }
    }

    fn visit_filter_regions(&self, source: &str, mut visit: impl FnMut(Range<usize>, bool)) {
        fn regions(
            matches: impl Iterator<Item = Range<usize>>,
            source_end: usize,
            allow: bool,
            visit: &mut impl FnMut(Range<usize>, bool),
        ) {
            let mut end = 0;
            for range in matches {
                visit(end..range.start, allow);
                end = range.end;
                visit(range, !allow);
            }
            visit(end..source_end, allow);
        }
        match &self.filter {
            FilterPattern::Scalar(predicate) => regions(
                source
                    .char_indices()
                    .filter(|&(_, ch)| predicate(ch))
                    .map(|(offset, ch)| offset..offset + ch.len_utf8()),
                source.len(),
                self.allow,
                &mut visit,
            ),
            FilterPattern::Literal(literal) => regions(
                source
                    .match_indices(literal.as_ref())
                    .map(|(offset, value)| offset..offset + value.len()),
                source.len(),
                self.allow,
                &mut visit,
            ),
            FilterPattern::Regex(regex) => regions(
                regex.find_iter(source).map(|found| found.range()),
                source.len(),
                self.allow,
                &mut visit,
            ),
        }
    }

    /// Applies the filter to Flutter editing state without converting its
    /// UTF-16 offsets to byte indices. In particular, an absent selection
    /// stays absent, and an equal-length replacement preserves interior
    /// UTF-16 coordinates even when the UTF-8 representation changes.
    #[must_use]
    pub fn format_flutter_edit_update(
        &self,
        _old: &FlutterTextEditingValue,
        new: &FlutterTextEditingValue,
    ) -> FlutterTextEditingValue {
        let selection = new.selection.is_valid().then_some(new.selection);
        let composing = new
            .composing
            .filter(|range| range.is_valid() && !range.is_collapsed());
        let original = [
            selection.map(|s| s.base_offset),
            selection.map(|s| s.extent_offset),
            composing.and_then(|r| i64::try_from(r.start).ok()),
            composing.and_then(|r| i64::try_from(r.end).ok()),
        ];
        let mut mapped = original;
        let mut output = String::with_capacity(new.text.len());
        let replacement = self.replacement.as_deref().unwrap_or_default();
        let replacement_units = replacement.encode_utf16().count() as i64;
        let mut start = 0i64;
        self.visit_filter_regions(&new.text, |range, banned| {
            if range.is_empty() {
                return;
            }
            let source = &new.text[range];
            let units = if source.is_ascii() {
                source.len()
            } else {
                source.encode_utf16().count()
            } as i64;
            let end = start + units;
            output.push_str(if banned { replacement } else { source });
            if banned && replacement_units != units {
                for (original, mapped) in original.into_iter().zip(&mut mapped) {
                    if let (Some(offset), Some(current)) = (original, mapped) {
                        let inserted = if offset <= start && offset < end {
                            0
                        } else {
                            replacement_units
                        };
                        let removed = offset.clamp(start, end) - start;
                        *current = current.saturating_add(inserted - removed);
                    }
                }
            }
            start = end;
        });
        let [base, extent, composing_start, composing_end] = mapped;
        let selection = base.zip(extent).zip(selection).map_or_else(
            || FlutterTextSelection::new(-1, -1),
            |((base_offset, extent_offset), selection)| FlutterTextSelection {
                base_offset,
                extent_offset,
                ..selection
            },
        );
        let composing = composing_start
            .zip(composing_end)
            .filter(|(start, end)| start != end)
            .and_then(|(start, end)| {
                Some(TextRange::new(start.try_into().ok()?, end.try_into().ok()?))
            });
        FlutterTextEditingValue {
            text: output,
            selection,
            composing,
        }
    }
}

/// Enforcement policy for maximum text length.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MaxLengthEnforcement {
    /// Preserve text regardless of length; normalize editing ranges only.
    None,
    /// Enforce the limit on every update, including active composition.
    #[default]
    Enforced,
    /// Allow a valid composing range to exceed the limit until it ends.
    TruncateAfterCompositionEnds,
}

/// Limits text to extended grapheme clusters (user-perceived characters).
/// Offsets remain UTF-8 byte offsets. The incoming selection is clamped to the
/// output. Invalid composition ranges are removed; truncation also discards a
/// composition that collapses. When an over-limit
/// edit is rejected, the previous value is returned unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LengthLimitingTextInputFormatter {
    pub max_length: usize,
    pub max_length_enforcement: MaxLengthEnforcement,
}

enum LengthDecision {
    Accept,
    Reject,
    Truncate(usize),
}

impl LengthLimitingTextInputFormatter {
    #[must_use]
    pub const fn new(max_length: usize) -> Self {
        Self::with_enforcement(
            max_length,
            Self::default_enforcement(TargetPlatform::host(), cfg!(target_arch = "wasm32")),
        )
    }

    /// The host's default length policy. Web uses deferred enforcement
    /// regardless of the underlying keyboard platform.
    #[must_use]
    pub const fn default_enforcement(
        platform: TargetPlatform,
        is_web: bool,
    ) -> MaxLengthEnforcement {
        if !is_web && matches!(platform, TargetPlatform::Android | TargetPlatform::Windows) {
            MaxLengthEnforcement::Enforced
        } else {
            MaxLengthEnforcement::TruncateAfterCompositionEnds
        }
    }

    /// Truncates to the first `max_length` extended grapheme clusters.
    /// Range endpoints are sorted and clamped to the retained text.
    #[must_use]
    pub fn truncate(value: TextEditingValue, max_length: usize) -> TextEditingValue {
        let segmenter = icu_segmenter::GraphemeClusterSegmenter::new();
        let end = segmenter
            .segment_str(&value.text)
            .nth(max_length)
            .unwrap_or(value.text.len());
        Self::truncate_at(value, end)
    }

    fn truncate_at(mut value: TextEditingValue, end: usize) -> TextEditingValue {
        value.text.truncate(end);
        let selection = value.selection.clamp_to(&value.text);
        value.selection = TextSelection::new(
            selection.base.min(selection.extent),
            selection.base.max(selection.extent),
        );
        value.composing = value
            .composing
            .filter(|range| range.is_valid())
            .map(|range| range.clamp_to(&value.text))
            .filter(|range| !range.is_empty());
        value
    }

    /// Formats Flutter's signed UTF-16 state without snapping a selection
    /// that lies within a surrogate pair. Text is always truncated at a
    /// complete grapheme boundary; only the coordinates retain UTF-16.
    #[must_use]
    pub fn format_flutter_edit_update(
        &self,
        old: &FlutterTextEditingValue,
        new: &FlutterTextEditingValue,
    ) -> FlutterTextEditingValue {
        let composing =
            |value: &FlutterTextEditingValue| value.composing.is_some_and(|range| range.is_valid());
        let end = match self.length_decision(
            &old.text,
            &new.text,
            old.selection.base_offset == old.selection.extent_offset,
            composing(old),
            composing(new),
        ) {
            LengthDecision::Accept => return new.clone(),
            LengthDecision::Reject => return old.clone(),
            LengthDecision::Truncate(end) => end,
        };
        let text = &new.text[..end];
        let units = text.encode_utf16().count();
        let limit = units as i64;
        let mut selection = new.selection;
        let (base, extent) = (selection.base_offset, selection.extent_offset);
        selection.base_offset = base.min(extent).min(limit);
        selection.extent_offset = base.max(extent).min(limit);
        let composing = new
            .composing
            .filter(|range| range.start < units && range.is_valid() && !range.is_collapsed())
            .map(|range| TextRange::new(range.start, range.end.min(units)));
        FlutterTextEditingValue {
            text: text.to_owned(),
            selection,
            composing,
        }
    }

    fn length_decision(
        &self,
        old_text: &str,
        new_text: &str,
        old_selection_is_collapsed: bool,
        old_composing_is_valid: bool,
        new_composing_is_valid: bool,
    ) -> LengthDecision {
        // A grapheme occupies at least one UTF-8 byte. An at-most-length
        // byte buffer cannot exceed the grapheme limit.
        if self.max_length_enforcement == MaxLengthEnforcement::None
            || new_text.len() <= self.max_length
        {
            return LengthDecision::Accept;
        }
        let segmenter = icu_segmenter::GraphemeClusterSegmenter::new();
        let end = segmenter
            .segment_str(new_text)
            .nth(self.max_length)
            .unwrap_or(new_text.len());
        if end == new_text.len() {
            return LengthDecision::Accept;
        }
        let (reject_at_limit, truncate) = match self.max_length_enforcement {
            MaxLengthEnforcement::None => unreachable!(),
            MaxLengthEnforcement::Enforced => (old_selection_is_collapsed, true),
            MaxLengthEnforcement::TruncateAfterCompositionEnds => {
                (!old_composing_is_valid, !new_composing_is_valid)
            }
        };
        if reject_at_limit
            && self.max_length != 0
            && old_text.len() >= self.max_length
            && segmenter.segment_str(old_text).nth(self.max_length) == Some(old_text.len())
        {
            LengthDecision::Reject
        } else if truncate {
            LengthDecision::Truncate(end)
        } else {
            LengthDecision::Accept
        }
    }

    #[must_use]
    pub const fn with_enforcement(max_length: usize, enforcement: MaxLengthEnforcement) -> Self {
        Self {
            max_length,
            max_length_enforcement: enforcement,
        }
    }
}

impl TextInputFormatter for LengthLimitingTextInputFormatter {
    fn format_edit_update(
        &self,
        old_value: &TextEditingValue,
        new_value: &TextEditingValue,
    ) -> TextEditingValue {
        let mut value = new_value.clone();
        value.composing = value
            .composing
            .filter(|range| range.is_valid())
            .map(|range| range.clamp_to(&value.text));
        match self.length_decision(
            &old_value.text,
            &value.text,
            old_value.selection.is_collapsed(),
            old_value.composing.is_some_and(|range| range.is_valid()),
            value.composing.is_some(),
        ) {
            LengthDecision::Reject => return old_value.clone(),
            LengthDecision::Truncate(end) => return Self::truncate_at(value, end),
            LengthDecision::Accept => {}
        }
        value.selection = value.selection.clamp_to(&value.text);
        value
    }
}
