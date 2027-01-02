//! Flutter's widget-side spell check (`widgets/spell_check.dart`): the
//! configuration an [`EditableText`](crate::EditableText) takes, and the
//! text span that styles misspelled words.

use std::{
    fmt,
    ops::Range,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use incular_config::TargetPlatform;
use incular_platform::{SpellCheckResults, SpellCheckService, SuggestionSpan};
use incular_text::{TextDecoration, TextEditingValue, TextSpan, TextStyle};

/// Creates a field-specific checker for an embedder's native spelling service.
pub type DefaultSpellCheckProvider = Rc<dyn Fn() -> Rc<dyn SpellCheckService>>;

/// An invalid spell-check configuration for an editable field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SpellCheckConfigurationError {
    #[error(
        "spellCheckConfiguration must specify a misspelledTextStyle if spell check behavior is desired"
    )]
    MissingMisspelledTextStyle,
}

/// Flutter's `SpellCheckConfiguration`: whether an editable text checks its
/// spelling, with which service, and how misspelled words look.
///
/// Spell checking runs only with a service and a misspelled text style.
/// When the embedder supplies a platform default, a configuration without
/// a custom checker uses it. Otherwise that configuration stays off.
///
/// A custom toolbar builder can display suggestions without choosing a design system.
#[derive(Clone, Default)]
pub struct SpellCheckConfiguration {
    spell_check_service: Option<Rc<dyn SpellCheckService>>,
    misspelled_text_style: Option<TextStyle>,
    misspelled_selection_color: Option<incular_core::Color>,
    toolbar_builder: Option<crate::EditableTextContextMenuBuilder>,
    collapse_suggestion_selection: bool,
    suggest_deletion: bool,
    enabled: bool,
}

impl SpellCheckConfiguration {
    /// An enabled configuration with no service or style yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            enabled: true,
            ..Self::default()
        }
    }

    /// Flutter `SpellCheckConfiguration.disabled()`.
    #[must_use]
    pub fn disabled() -> Self {
        Self::default()
    }

    /// Validates a configuration before assigning it to a field.
    ///
    /// Enabled configurations need a style, regardless of whether their
    /// service is supplied directly or by the host at mount time.
    pub fn validate(&self) -> Result<(), SpellCheckConfigurationError> {
        if self.enabled && self.misspelled_text_style.is_none() {
            return Err(SpellCheckConfigurationError::MissingMisspelledTextStyle);
        }
        Ok(())
    }

    /// The service that checks the text.
    #[must_use]
    pub fn spell_check_service(mut self, service: impl SpellCheckService + 'static) -> Self {
        self.spell_check_service = Some(Rc::new(service));
        self
    }

    /// The service, shared with other configurations.
    #[must_use]
    pub fn shared_spell_check_service(mut self, service: Rc<dyn SpellCheckService>) -> Self {
        self.spell_check_service = Some(service);
        self
    }

    /// The style merged over the field's style for misspelled words.
    #[must_use]
    pub fn misspelled_text_style(mut self, style: TextStyle) -> Self {
        self.misspelled_text_style = Some(style);
        self
    }

    /// The selection highlight while the suggestions toolbar is visible.
    #[must_use]
    pub fn misspelled_selection_color(mut self, color: incular_core::Color) -> Self {
        self.misspelled_selection_color = Some(color);
        self
    }

    /// The alternate highlight, if supplied.
    #[must_use]
    pub fn suggestions_selection_color(&self) -> Option<incular_core::Color> {
        self.misspelled_selection_color
    }

    /// Flutter `spellCheckSuggestionsToolbarBuilder`: renders the custom
    /// menu for the current misspelling and its available replacements.
    #[must_use]
    pub fn spell_check_suggestions_toolbar_builder(
        mut self,
        builder: impl for<'a> Fn(&crate::BuildContext<'a>, &crate::TextContextMenu) -> crate::Widget
        + 'static,
    ) -> Self {
        self.toolbar_builder = Some(Rc::new(builder));
        self
    }

    /// The toolbar builder, if configured.
    #[must_use]
    pub fn suggestions_toolbar_builder(&self) -> Option<&crate::EditableTextContextMenuBuilder> {
        self.toolbar_builder.as_ref()
    }

    /// Move the caret to the end of a toolbar replacement. By default,
    /// the existing selection is adjusted to the edit without collapsing it.
    #[must_use]
    pub fn collapse_suggestion_selection(mut self, collapse: bool) -> Self {
        self.collapse_suggestion_selection = collapse;
        self
    }

    /// Whether a suggestion moves the caret to the end of its replacement.
    #[must_use]
    pub fn collapses_suggestion_selection(&self) -> bool {
        self.collapse_suggestion_selection
    }

    /// Offers a deletion action beside the spell-check replacements.
    #[must_use]
    pub fn suggestion_delete_action(mut self, enabled: bool) -> Self {
        self.suggest_deletion = enabled;
        self
    }

    #[must_use]
    pub fn offers_suggestion_delete_action(&self) -> bool {
        self.suggest_deletion
    }

    /// Flutter `spellCheckEnabled`: false only for
    /// [`Self::disabled`].
    #[must_use]
    pub fn spell_check_enabled(&self) -> bool {
        self.enabled
    }

    /// The service, if any.
    #[must_use]
    pub fn service(&self) -> Option<&Rc<dyn SpellCheckService>> {
        self.spell_check_service.as_ref()
    }

    /// The misspelled text style, if any.
    #[must_use]
    pub fn misspelled_style(&self) -> Option<&TextStyle> {
        self.misspelled_text_style.as_ref()
    }

    pub(crate) fn active_style(&self) -> Option<&TextStyle> {
        if self.enabled {
            self.misspelled_text_style.as_ref()
        } else {
            None
        }
    }
}

impl PartialEq for SpellCheckConfiguration {
    fn eq(&self, other: &Self) -> bool {
        let same_service = match (&self.spell_check_service, &other.spell_check_service) {
            (Some(left), Some(right)) => Rc::ptr_eq(left, right),
            (None, None) => true,
            _ => false,
        };
        same_service
            && self.misspelled_text_style == other.misspelled_text_style
            && self.misspelled_selection_color == other.misspelled_selection_color
            && crate::util::same_rc(&self.toolbar_builder, &other.toolbar_builder)
            && self.collapse_suggestion_selection == other.collapse_suggestion_selection
            && self.suggest_deletion == other.suggest_deletion
            && self.enabled == other.enabled
    }
}

impl fmt::Debug for SpellCheckConfiguration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpellCheckConfiguration")
            .field("enabled", &self.enabled)
            .field(
                "collapse_suggestion_selection",
                &self.collapse_suggestion_selection,
            )
            .field("suggestion_delete_action", &self.suggest_deletion)
            .field("service", &self.spell_check_service.is_some())
            .field("misspelled_text_style", &self.misspelled_text_style)
            .field(
                "misspelled_selection_color",
                &self.misspelled_selection_color,
            )
            .field("toolbar_builder", &self.toolbar_builder.is_some())
            .finish()
    }
}

/// Dart's `\w`: ASCII letters, digits and underscore.
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Dart's `\b` at byte `index` of `text`.
fn is_word_boundary(text: &str, index: usize) -> bool {
    let before = text[..index].chars().next_back().is_some_and(is_word);
    let after = text[index..].chars().next().is_some_and(is_word);
    before != after
}

/// The first index of `word` in `text` with a word boundary on both sides,
/// Dart's `text.indexOf(RegExp('\\b${RegExp.escape(word)}\\b'))`.
fn find_whole_word(text: &str, word: &str) -> Option<usize> {
    text.match_indices(word)
        .map(|(index, _)| index)
        .find(|&index| is_word_boundary(text, index) && is_word_boundary(text, index + word.len()))
}

fn span(range: Range<usize>, suggestions: &[String]) -> SuggestionSpan {
    SuggestionSpan {
        range,
        suggestions: suggestions.to_vec(),
    }
}

/// Flutter's `_correctSpellCheckResults`: moves the spans of results for
/// `results_text` onto `new_text`, following each misspelled word that was
/// pushed along and dropping words that changed.
fn correct_spell_check_results(
    new_text: &str,
    results_text: &str,
    results: &[SuggestionSpan],
) -> Vec<SuggestionSpan> {
    let mut corrected = Vec::with_capacity(results.len());
    let mut offset: isize = 0;
    let mut search_start = 0usize;
    for current in results {
        let Some(word) = results_text.get(current.range.clone()) else {
            continue;
        };
        let length = current.range.len();
        let found = new_text
            .get(search_start..)
            .and_then(|rest| find_whole_word(rest, word));
        let start = current.range.start as isize;
        let found_exactly = found.is_some_and(|index| current.range.start == index + search_start);
        let found_with_offset =
            found.is_some_and(|index| start + offset == (index + search_start) as isize);
        if found_exactly || found_with_offset {
            let adjusted_start = (start + offset).max(0) as usize;
            let adjusted = adjusted_start..adjusted_start + length;
            search_start = (adjusted.end + 1).min(new_text.len());
            corrected.push(span(adjusted, &current.suggestions));
        } else if let Some(index) = found {
            let adjusted_start = search_start + index;
            let adjusted_end = adjusted_start + length;
            search_start = (adjusted_end + 1).min(new_text.len());
            offset = adjusted_start as isize - start;
            corrected.push(span(adjusted_start..adjusted_end, &current.suggestions));
        }
        // Moves past a multi-byte character so later searches start on a
        // character boundary.
        while search_start < new_text.len() && !new_text.is_char_boundary(search_start) {
            search_start += 1;
        }
    }
    corrected
}

/// A slice of `text`, or nothing when the range is not on character
/// boundaries.
fn piece(text: &str, range: Range<usize>, style: Option<&TextStyle>) -> Option<TextSpan> {
    let slice = text.get(range)?;
    let mut span = TextSpan::new(slice);
    span.style = style.cloned();
    Some(span)
}

/// Keep the rendering cursor monotonic and on character boundaries even if a
/// user-provided checker returns malformed or overlapping byte ranges.
fn suggestion_range(text: &str, range: &Range<usize>, pointer: usize) -> Option<Range<usize>> {
    let start = range.start;
    let end = range.end.min(text.len());
    (pointer <= start && start < end && text.is_char_boundary(start) && text.is_char_boundary(end))
        .then_some(start..end)
}

/// Flutter's `_buildSubtreesWithoutComposingRegion`.
fn subtrees_without_composing_region(
    spans: &[SuggestionSpan],
    value: &TextEditingValue,
    style: Option<&TextStyle>,
    misspelled: &TextStyle,
    cursor_index: Option<usize>,
) -> Vec<TextSpan> {
    let text = value.text.as_str();
    let joint = style.map_or_else(|| misspelled.clone(), |style| style.merge(misspelled));
    // Each span adds at most a gap piece and its own piece, plus a tail.
    let mut children = Vec::with_capacity(spans.len() * 2 + 1);
    let mut pointer = 0;
    for current in spans {
        let Some(range) = suggestion_range(text, &current.range, pointer) else {
            continue;
        };
        if range.start > pointer {
            children.extend(piece(text, pointer..range.start, style));
        }
        let cursor_inside =
            cursor_index.is_some_and(|cursor| range.start <= cursor && cursor <= current.range.end);
        let piece_style = if cursor_inside { style } else { Some(&joint) };
        pointer = range.end;
        children.extend(piece(text, range, piece_style));
    }
    if pointer < text.len() {
        children.extend(piece(text, pointer..text.len(), style));
    }
    children
}

/// Flutter's `_buildSubtreesWithComposingRegion`, used on Android: the
/// composing region is underlined instead of a misspelled style.
fn subtrees_with_composing_region(
    spans: &[SuggestionSpan],
    value: &TextEditingValue,
    style: Option<&TextStyle>,
    misspelled: &TextStyle,
    composing_within_current_text_range: bool,
) -> Vec<TextSpan> {
    let text = value.text.as_str();
    // Flutter represents an absent composing range with negative endpoints.
    // Do not turn that into a real collapsed range at the start of the text.
    let composing = value
        .composing
        .filter(|range| !composing_within_current_text_range && range.is_valid_for(text))
        .map(|range| range.start..range.end);
    let underline = TextStyle::new().decoration(TextDecoration::UNDERLINE);
    let composing_style = style.map_or_else(|| underline.clone(), |style| style.merge(&underline));
    let joint = style.map_or_else(|| misspelled.clone(), |style| style.merge(misspelled));
    // A gap can add three pieces (composing region split) before each span.
    let mut children = Vec::with_capacity(spans.len() * 4 + 3);
    let add_composing = |children: &mut Vec<TextSpan>, pointer: usize, composing: &Range<usize>| {
        // Flutter's `_addComposingRegionTextSpans`.
        children.extend(piece(text, pointer..composing.start, style));
        children.extend(piece(text, composing.clone(), Some(&composing_style)));
    };
    let mut pointer = 0;
    for current in spans {
        let Some(region) = suggestion_range(text, &current.range, pointer) else {
            continue;
        };
        if region.start > pointer {
            let end = region.start;
            if let Some(composing) = &composing
                && composing.start >= pointer
                && composing.end <= end
            {
                add_composing(&mut children, pointer, composing);
                children.extend(piece(text, composing.end..end, style));
            } else {
                children.extend(piece(text, pointer..end, style));
            }
        }
        let is_composing = composing
            .as_ref()
            .is_some_and(|range| region.start >= range.start && region.end <= range.end);
        let piece_style = if is_composing {
            &composing_style
        } else {
            &joint
        };
        pointer = region.end;
        children.extend(piece(text, region, Some(piece_style)));
    }
    if pointer < text.len() {
        if let Some(composing) = &composing
            && pointer < composing.start
        {
            add_composing(&mut children, pointer, composing);
            if composing.end != text.len() {
                children.extend(piece(text, composing.end..text.len(), style));
            }
        } else {
            children.extend(piece(text, pointer..text.len(), style));
        }
    }
    children
}

/// Flutter's `buildTextSpanWithSpellCheckSuggestions`: the editable text's
/// span with each misspelled word in `style` merged with
/// `misspelled_text_style`. Results for an older text are first moved onto
/// the current text. A misspelled word holding the caret keeps the plain
/// style. On Android the composing region is underlined instead, as in
/// Flutter; `composing_within_current_text_range` is Flutter's
/// `composingRegionOutOfRange` flag that turns that off.
#[must_use]
pub fn build_text_span_with_spell_check_suggestions(
    value: &TextEditingValue,
    composing_within_current_text_range: bool,
    style: Option<&TextStyle>,
    misspelled_text_style: &TextStyle,
    results: &SpellCheckResults,
    platform: TargetPlatform,
) -> TextSpan {
    build_spell_check_text_span(
        value,
        composing_within_current_text_range,
        style,
        misspelled_text_style,
        results,
        platform,
        Some(value.selection.base),
    )
}

pub(crate) fn build_spell_check_text_span(
    value: &TextEditingValue,
    composing_within_current_text_range: bool,
    style: Option<&TextStyle>,
    misspelled_text_style: &TextStyle,
    results: &SpellCheckResults,
    platform: TargetPlatform,
    caret: Option<usize>,
) -> TextSpan {
    let corrected;
    let spans = if results.spell_checked_text == value.text {
        results.suggestion_spans.as_slice()
    } else {
        corrected = correct_spell_check_results(
            &value.text,
            &results.spell_checked_text,
            &results.suggestion_spans,
        );
        corrected.as_slice()
    };
    let children = if platform == TargetPlatform::Android {
        subtrees_with_composing_region(
            spans,
            value,
            style,
            misspelled_text_style,
            composing_within_current_text_range,
        )
    } else {
        subtrees_without_composing_region(spans, value, style, misspelled_text_style, caret)
    };
    let mut root = TextSpan::new("");
    root.style = style.cloned();
    root.children = children.into_iter().map(Into::into).collect();
    root
}

/// One text field's spell check results, Flutter's
/// `EditableTextState.spellCheckResults`. Checks answer asynchronously; a
/// session dropped with its field ignores late answers, as Flutter's
/// `mounted` check does.
#[derive(Default)]
pub(crate) struct SpellCheckSession {
    results: std::cell::RefCell<Option<SpellCheckResults>>,
    revision: std::cell::Cell<u64>,
    generation: std::cell::Cell<u64>,
    last_service: std::cell::RefCell<Option<(Rc<dyn SpellCheckService>, incular_config::Locale)>>,
    binding: std::cell::RefCell<Option<incular_text::TextEditingController>>,
}

impl fmt::Debug for SpellCheckSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpellCheckSession")
            .field("revision", &self.revision.get())
            .finish_non_exhaustive()
    }
}

impl SpellCheckSession {
    /// Flutter `_performSpellCheck`: asks `service` to check `text` and keeps
    /// the answer. A cancelled or failed check keeps the previous results.
    pub(crate) fn request(
        self: &Rc<Self>,
        service: &Rc<dyn SpellCheckService>,
        locale: &incular_config::Locale,
        text: &str,
        controller: &incular_text::TextEditingController,
    ) {
        let generation = self.generation.get().wrapping_add(1);
        self.generation.set(generation);
        self.last_service
            .replace(Some((service.clone(), locale.clone())));
        let session = Rc::downgrade(self);
        let checked = text.to_owned();
        let snapshot = (service.supports_word_actions() || service.supports_lazy_suggestions())
            .then(|| (controller.clone(), controller.revisions().0));
        service.fetch_spell_check_suggestions(
            locale,
            text,
            Box::new(move |spans| {
                let (Some(spans), Some(session)) = (spans, session.upgrade()) else {
                    return;
                };
                if session.generation.get() != generation
                    || snapshot
                        .as_ref()
                        .is_some_and(|(controller, revision)| controller.revisions().0 != *revision)
                {
                    return;
                }
                *session.results.borrow_mut() = Some(SpellCheckResults::new(checked, spans));
                session.revision.set(session.revision.get() + 1);
                // The field lays out again with the new spans.
                incular_animation::scheduler::schedule_frame();
            }),
        );
    }

    pub(crate) fn bound_controller_changed(
        &self,
        controller: &incular_text::TextEditingController,
    ) -> bool {
        self.binding
            .borrow()
            .as_ref()
            .is_some_and(|previous| previous != controller)
    }

    pub(crate) fn bind(
        &self,
        service: &Rc<dyn SpellCheckService>,
        controller: &incular_text::TextEditingController,
        native_locale: Option<&incular_config::Locale>,
    ) {
        let replaced =
            self.bound_controller_changed(controller)
                || self.last_service.borrow().as_ref().is_some_and(
                    |(previous, previous_locale)| {
                        !Rc::ptr_eq(previous, service)
                            || native_locale.is_some_and(|locale| locale != previous_locale)
                    },
                );
        if replaced {
            self.clear();
        }
        self.binding.replace(Some(controller.clone()));
    }

    pub(crate) fn clear(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        self.results.borrow_mut().take();
        let previous = self.last_service.borrow_mut().take();
        if let Some((service, _)) = previous {
            service.cancel_pending();
        }
        self.revision.set(self.revision.get().wrapping_add(1));
    }

    pub(crate) fn word_buttons(
        self: &Rc<Self>,
        controller: &incular_text::TextEditingController,
        span: &SuggestionSpan,
    ) -> Vec<crate::ContextMenuButtonItem> {
        let Some((service, locale)) = self.last_service.borrow().clone() else {
            return Vec::new();
        };
        if !service.supports_word_actions() {
            return Vec::new();
        }
        let Some(results) = self.results() else {
            return Vec::new();
        };
        if !controller.with_value(|value| value.text == results.spell_checked_text) {
            return Vec::new();
        }
        let Some(word) = results
            .spell_checked_text
            .get(span.range.clone())
            .map(str::to_owned)
        else {
            return Vec::new();
        };
        let revision = controller.revisions();
        let generation = self.generation.get();
        [
            (
                "Learn spelling",
                incular_platform::SpellCheckWordAction::Learn,
            ),
            (
                "Ignore spelling",
                incular_platform::SpellCheckWordAction::Ignore,
            ),
        ]
        .into_iter()
        .map(|(label, action)| {
            let session = Rc::downgrade(self);
            let controller = controller.clone();
            let service = Rc::downgrade(&service);
            let locale = locale.clone();
            let word = word.clone();
            crate::ContextMenuButtonItem::custom(label, move || {
                let (Some(session), Some(service)) = (session.upgrade(), service.upgrade()) else {
                    return;
                };
                if session.generation.get() != generation || controller.revisions() != revision {
                    return;
                }
                let weak = Rc::downgrade(&session);
                let controller = controller.clone();
                let next_service = Rc::downgrade(&service);
                let next_locale = locale.clone();
                service.word_action(
                    &locale,
                    &word,
                    action,
                    Box::new(move |result| {
                        let (Some(session), Some(service)) =
                            (weak.upgrade(), next_service.upgrade())
                        else {
                            return;
                        };
                        let same_binding = !session.bound_controller_changed(&controller)
                            && session.last_service.borrow().as_ref().is_some_and(
                                |(current, current_locale)| {
                                    Rc::ptr_eq(current, &service) && *current_locale == next_locale
                                },
                            );
                        if result.is_ok() && same_binding {
                            session.request(
                                &service,
                                &next_locale,
                                &controller.text(),
                                &controller,
                            );
                        }
                    }),
                );
            })
        })
        .collect()
    }

    pub(crate) fn lazy_suggestions(&self) -> bool {
        self.last_service
            .borrow()
            .as_ref()
            .is_some_and(|(service, _)| service.supports_lazy_suggestions())
    }

    pub(crate) fn fetch_word_suggestions(
        self: &Rc<Self>,
        controller: &incular_text::TextEditingController,
        span: &SuggestionSpan,
        cancelled: Arc<AtomicBool>,
        done: incular_platform::SpellCheckSuggestionsCallback,
    ) -> bool {
        let Some((service, locale)) = self.last_service.borrow().clone() else {
            return false;
        };
        if !service.supports_lazy_suggestions() || cancelled.load(Ordering::Acquire) {
            return false;
        }
        let paragraph = {
            let Some(results) = self.received() else {
                return false;
            };
            let text = &results.spell_checked_text;
            if !controller.with_value(|value| value.text == *text) {
                return false;
            }
            let (Some(before), Some(word), Some(after)) = (
                text.get(..span.range.start),
                text.get(span.range.clone()),
                text.get(span.range.end..),
            ) else {
                return false;
            };
            let delimiters = ['\n', '\r', '\u{2028}', '\u{2029}'];
            if word.is_empty() || word.contains(delimiters) {
                return false;
            }
            let start = before.rfind(delimiters).map_or(0, |at| {
                at + before[at..].chars().next().expect("delimiter").len_utf8()
            });
            let end = after.find(delimiters).map_or(text.len(), |at| {
                span.range.end + at + after[at..].chars().next().expect("delimiter").len_utf8()
            });
            (
                text[start..end].to_owned(),
                (span.range.start - start)..(span.range.end - start),
            )
        };
        let generation = self.generation.get();
        let revisions = controller.revisions();
        let controller = controller.clone();
        let weak = Rc::downgrade(self);
        let token = cancelled.clone();
        service.fetch_word_suggestions(
            &locale,
            &paragraph.0,
            paragraph.1,
            cancelled,
            Box::new(move |result| {
                if !token.load(Ordering::Acquire)
                    && weak.upgrade().is_some_and(|session| {
                        session.generation.get() == generation
                            && !session.bound_controller_changed(&controller)
                            && controller.revisions() == revisions
                    })
                {
                    done(result);
                }
            }),
        );
        true
    }

    pub(crate) fn requires_current_text(&self) -> bool {
        self.last_service
            .borrow()
            .as_ref()
            .is_some_and(|(service, _)| {
                service.supports_word_actions() || service.supports_lazy_suggestions()
            })
    }

    /// Flutter `_spellCheckResultsReceived`: the results, when they have at
    /// least one span.
    pub(crate) fn received(&self) -> Option<std::cell::Ref<'_, SpellCheckResults>> {
        std::cell::Ref::filter_map(self.results.borrow(), |results| {
            results
                .as_ref()
                .filter(|results| !results.suggestion_spans.is_empty())
        })
        .ok()
    }

    /// The latest results, spans or not.
    pub(crate) fn results(&self) -> Option<SpellCheckResults> {
        self.results.borrow().clone()
    }

    /// Bumped by each answer.
    pub(crate) fn revision(&self) -> u64 {
        self.revision.get()
    }
}
