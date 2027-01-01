//! The view iOS types into, after Flutter's `FlutterTextInputView`.
//!
//! It draws nothing. UIKit reads and edits the field through `UITextInput`;
//! each edit goes to the runtime as the field's whole new state.

use super::{
    super::{defer, platform_views},
    edit_menu::EditMenu,
    ns_rect,
    scribble::{PencilFocus, Placeholder, SelectionRect},
    traits,
};
use incular_core::Offset;
use incular_mobile::{character_rects::CharacterRects, text_mirror::TextMirror};
use incular_platform::{
    FloatingCursorDragState, FlutterFloatingCursorPoint, FlutterSelectionRect, HandwritingEvent,
    PlatformEvent, SystemContextMenuEntry, TextInputAction, TextInputClientId,
    TextInputConfiguration, TextInputGeometry, TextInputState, TextInputTraits, TextInputType,
    autofill::{AutofillField, AutofillFieldId},
};
use objc2::{
    ClassType, DefinedClass, MainThreadOnly, available, define_class, msg_send,
    rc::{Allocated, Retained, Weak},
    runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel},
    sel,
};
use objc2_foundation::{
    CopyingHelper, MainThreadMarker, NSArray, NSAttributedString, NSAttributedStringKey,
    NSComparisonResult, NSCopying, NSDictionary, NSInteger, NSPoint, NSRange, NSRect, NSSet,
    NSSize, NSString, NSZone,
};
use objc2_ui_kit::{
    NSObjectUIAccessibilityFocus, NSWritingDirection, UIColor, UIEvent, UIInputViewController,
    UIKeyInput, UIKeyboardAppearance, UIKeyboardType, UIPasteboard, UIResponder, UIReturnKeyType,
    UIScribbleInteraction, UIScribbleInteractionDelegate, UITextAutocapitalizationType,
    UITextAutocorrectionType, UITextDirection, UITextField, UITextGranularity,
    UITextInlinePredictionType, UITextInput, UITextInputDelegate, UITextInputStringTokenizer,
    UITextInputTokenizer, UITextInputTraits, UITextInteraction, UITextInteractionMode,
    UITextLayoutDirection, UITextPlaceholder, UITextPosition, UITextRange, UITextSelectionRect,
    UITextSmartDashesType, UITextSmartQuotesType, UITextSpellCheckingType, UITextStorageDirection,
    UITouch, UITraitEnvironment, UIUserInterfaceIdiom, UIView,
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    ops::Range,
    ptr::NonNull,
    rc::Rc,
};

/// What UIKit takes as "not known yet", which keeps the candidate list away
/// until the caret's place arrives.
const UNKNOWN_RECT: NSRect = NSRect::new(NSPoint::new(-1.0, -1.0), NSSize::new(9999.0, 9999.0));

/// Seconds until a reader may use a view that took the keyboard.
const READABLE_DELAY: f64 = 0.5;

pub(crate) struct PositionIvars {
    index: usize,
    affinity: UITextStorageDirection,
}

define_class!(
    /// An offset in the field, in UTF-16 code units.
    #[unsafe(super(UITextPosition, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularTextPosition"]
    #[ivars = PositionIvars]
    pub(crate) struct Position;

    unsafe impl NSObjectProtocol for Position {}
);

impl Position {
    fn new(
        mtm: MainThreadMarker,
        index: usize,
        affinity: UITextStorageDirection,
    ) -> Retained<Self> {
        let this = mtm
            .alloc::<Self>()
            .set_ivars(PositionIvars { index, affinity });
        // SAFETY: `init` is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }

    fn at(mtm: MainThreadMarker, index: usize) -> Retained<Self> {
        Self::new(mtm, index, UITextStorageDirection::Forward)
    }
}

define_class!(
    /// A range of the field, in UTF-16 code units.
    #[unsafe(super(UITextRange, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularTextRange"]
    #[ivars = Range<usize>]
    pub(crate) struct TextRange;

    impl TextRange {
        #[unsafe(method_id(start))]
        fn start(&self) -> Retained<UITextPosition> {
            let position = Position::at(self.mtm(), self.ivars().start);
            Retained::into_super(position)
        }

        #[unsafe(method_id(end))]
        fn end(&self) -> Retained<UITextPosition> {
            let position = Position::new(
                self.mtm(),
                self.ivars().end,
                UITextStorageDirection::Backward,
            );
            Retained::into_super(position)
        }

        #[unsafe(method(isEmpty))]
        fn is_empty(&self) -> bool {
            self.ivars().is_empty()
        }
    }

    unsafe impl NSObjectProtocol for TextRange {}

    unsafe impl NSCopying for TextRange {
        #[unsafe(method_id(copyWithZone:))]
        fn copy_with_zone(&self, _zone: *mut NSZone) -> Retained<Self> {
            Self::new(self.mtm(), self.ivars().clone())
        }
    }
);

// SAFETY: `copyWithZone:` returns the same class.
unsafe impl CopyingHelper for TextRange {
    type Result = Self;
}

impl TextRange {
    fn new(mtm: MainThreadMarker, range: Range<usize>) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(range);
        // SAFETY: `init` is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }

    fn uikit(mtm: MainThreadMarker, range: Range<usize>) -> Retained<UITextRange> {
        Retained::into_super(Self::new(mtm, range))
    }
}

// UIKit may hand on a position or range that an earlier answer left out, though
// its headers declare the arguments of `UITextInput` as never nil. Rust forbids
// a reference that is nil, so each is an `Option`. As in Flutter, nil counts as
// the start of the text.

fn index(position: Option<&UITextPosition>) -> usize {
    position
        .and_then(|position| position.downcast_ref::<Position>())
        .map_or(0, |position| position.ivars().index)
}

fn affinity(position: Option<&UITextPosition>) -> UITextStorageDirection {
    position
        .and_then(|position| position.downcast_ref::<Position>())
        .map_or(UITextStorageDirection::Forward, |position| {
            position.ivars().affinity
        })
}

fn range(range: Option<&UITextRange>) -> Range<usize> {
    range
        .and_then(|range| range.downcast_ref::<TextRange>())
        .map_or(0..0, |range| range.ivars().clone())
}

/// The string's code units, keeping the half characters some keyboards send.
fn units(text: &NSString) -> Vec<u16> {
    let mut units = vec![0_u16; text.length()];
    if let Some(buffer) = NonNull::new(units.as_mut_ptr()) {
        // SAFETY: the buffer holds as many units as the range asks for.
        unsafe { text.getCharacters_range(buffer, NSRange::new(0, units.len())) };
    }
    units
}

define_class!(
    /// UIKit's tokenizer, with lines that end at line breaks: its own does
    /// not handle them.
    #[unsafe(super(UITextInputStringTokenizer, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularTextTokenizer"]
    #[ivars = Weak<InputView>]
    pub(crate) struct Tokenizer;

    unsafe impl NSObjectProtocol for Tokenizer {}

    unsafe impl UITextInputTokenizer for Tokenizer {
        #[unsafe(method_id(rangeEnclosingPosition:withGranularity:inDirection:))]
        fn range_enclosing(
            &self,
            position: Option<&UITextPosition>,
            granularity: UITextGranularity,
            direction: UITextDirection,
        ) -> Option<Retained<UITextRange>> {
            if granularity == UITextGranularity::Line {
                self.line_at(index(position), direction)
            } else {
                // SAFETY: forwarding to UITextInputStringTokenizer.
                unsafe {
                    msg_send![
                        super(self),
                        rangeEnclosingPosition: position,
                        withGranularity: granularity,
                        inDirection: direction
                    ]
                }
            }
        }
    }
);

impl Tokenizer {
    fn new(view: &InputView) -> Retained<Self> {
        let this = view.mtm().alloc::<Self>().set_ivars(Weak::new(view));
        let responder: &UIResponder = view;
        // SAFETY: `initWithTextInput:` is the designated initializer, and the
        // view adopts `UITextInput`.
        unsafe { msg_send![super(this), initWithTextInput: responder] }
    }

    fn line_at(
        &self,
        position: usize,
        direction: UITextDirection,
    ) -> Option<Retained<UITextRange>> {
        let view = self.ivars().load()?;
        let mirror = view.ivars().mirror.borrow();
        // A position at a boundary counts only when the next one in that
        // direction is inside, so nothing encloses the end of the text.
        if available!(ios = 17.0)
            && (position > mirror.len()
                || (position == mirror.len() && direction == UITextStorageDirection::Forward.0))
        {
            return None;
        }
        Some(TextRange::uikit(self.mtm(), mirror.line_at(position)))
    }
}

/// The pencil writes in the focused field. It keeps doing so until the text
/// it wrote arrived.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Writing {
    #[default]
    No,
    Yes,
    Ending,
}

pub(crate) struct InputIvars {
    /// `None` once the runtime moved on to another field.
    client: Cell<Option<TextInputClientId>>,
    /// The field for autofill, which fills it without the keyboard too.
    autofill: Cell<Option<AutofillFieldId>>,
    /// Another field of its form is a password.
    beside_password: Cell<bool>,
    configuration: RefCell<TextInputConfiguration>,
    mirror: RefCell<TextMirror>,
    input_delegate: RefCell<Weak<ProtocolObject<dyn UITextInputDelegate>>>,
    tokenizer: OnceCell<Retained<Tokenizer>>,
    interaction: OnceCell<Retained<UITextInteraction>>,
    menu: OnceCell<EditMenu>,
    /// An empty keyboard, for a field with one of its own.
    no_keyboard: OnceCell<Retained<UIInputViewController>>,
    /// The text field a password view passes for.
    password_field: OnceCell<Retained<UITextField>>,
    /// The caret or composing text, in the app's view.
    caret: Cell<Option<NSRect>>,
    floating_from: Cell<NSPoint>,
    is_floating: Cell<bool>,
    /// The characters of the last layout, moved along by later edits.
    characters: RefCell<CharacterRects>,
    laid_out: RefCell<Option<Rc<[FlutterSelectionRect]>>>,
    /// The field's size, which only a pencil needs.
    field_size: Cell<Option<NSSize>>,
    writing: Cell<Writing>,
    pencil_focus: Cell<PencilFocus>,
    /// Autofill or a reader may find the view.
    is_visible: Cell<bool>,
    /// UIKit took the keyboard away and may give it back by itself.
    report_restore: Cell<bool>,
    resigned_by_app: Cell<bool>,
    /// A reader may use the view, which it otherwise does not know.
    readable: Cell<bool>,
}

define_class!(
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularTextInputView"]
    #[ivars = InputIvars]
    pub(crate) struct InputView;

    impl InputView {
        /// Only the focused field may take the keyboard, so iOS cannot move
        /// the focus on its own.
        #[unsafe(method(canBecomeFirstResponder))]
        fn can_become_first_responder(&self) -> bool {
            self.ivars().client.get().is_some()
        }

        #[unsafe(method(becomeReadable:))]
        fn become_readable(&self, _argument: Option<&AnyObject>) {
            self.ivars().readable.set(self.isFirstResponder());
        }

        #[unsafe(method(accessibilityElementsHidden))]
        fn accessibility_elements_hidden(&self) -> bool {
            !self.ivars().readable.get()
        }

        /// The reader belongs on the field, not on this view.
        #[unsafe(method(accessibilityElementDidBecomeFocused))]
        fn accessibility_element_did_become_focused(&self) {
            if self.accessibilityElementIsFocused(self.mtm()) {
                super::super::accessibility::redirect_to_focused_field();
            }
        }

        /// On an iPad the view covers the field. Its touches go on to the
        /// app's view.
        #[unsafe(method(touchesBegan:withEvent:))]
        fn touches_began(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            self.pencil_moved_on();
            // SAFETY: forwarding to UIResponder's implementation.
            let () = unsafe { msg_send![super(self), touchesBegan: touches, withEvent: event] };
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            let was = self.isFirstResponder();
            // SAFETY: forwarding to UIResponder's implementation.
            let taken: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
            if taken && !was && self.isFirstResponder() && self.ivars().report_restore.take() {
                self.report_restored_focus();
            }
            taken
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            let was = self.isFirstResponder();
            // SAFETY: forwarding to UIResponder's implementation.
            let resigned: bool = unsafe { msg_send![super(self), resignFirstResponder] };
            let ivars = self.ivars();
            if let Some(client) = ivars.client.get().filter(|_| resigned) {
                if was {
                    ivars.report_restore.set(!ivars.resigned_by_app.get());
                }
                self.send(PlatformEvent::TextInputConnectionClosed(client));
            }
            if was && resigned {
                platform_views::focus_may_have_moved();
            }
            resigned
        }

        #[unsafe(method_id(inputViewController))]
        fn input_view_controller(&self) -> Option<Retained<UIInputViewController>> {
            let system = self.ivars().configuration.borrow().input_type.uses_system_keyboard();
            (!system).then(|| {
                self.ivars()
                    .no_keyboard
                    .get_or_init(|| UIInputViewController::new(self.mtm()))
                    .clone()
            })
        }

        #[unsafe(method(canPerformAction:withSender:))]
        fn can_perform_action(&self, action: Sel, sender: Option<&AnyObject>) -> bool {
            if action == sel!(paste:) {
                // SAFETY: a plain question on the main thread.
                unsafe { UIPasteboard::generalPasteboard().hasStrings() }
            } else if action == sel!(copy:) || action == sel!(cut:) || action == sel!(delete:) {
                !self.ivars().mirror.borrow().selection().is_empty()
            } else if action == sel!(selectAll:) {
                !self.ivars().mirror.borrow().is_empty()
            } else if action == sel!(captureTextFromCamera:) {
                true
            } else {
                // SAFETY: forwarding to UIResponder's implementation.
                unsafe { msg_send![super(self), canPerformAction: action, withSender: sender] }
            }
        }

        #[unsafe(method(cut:))]
        fn cut_text(&self, _sender: Option<&AnyObject>) {
            self.copy_selection();
            self.delete_selection();
        }

        #[unsafe(method(copy:))]
        fn copy_text(&self, _sender: Option<&AnyObject>) {
            self.copy_selection();
        }

        #[unsafe(method(paste:))]
        fn paste_text(&self, _sender: Option<&AnyObject>) {
            // SAFETY: a plain property read on the main thread.
            if let Some(text) = unsafe { UIPasteboard::generalPasteboard().string() } {
                self.edit(|mirror| mirror.insert(&units(&text)));
            }
        }

        #[unsafe(method(delete:))]
        fn delete_text(&self, _sender: Option<&AnyObject>) {
            self.delete_selection();
        }

        #[unsafe(method(selectAll:))]
        fn select_all_text(&self, _sender: Option<&AnyObject>) {
            let length = self.ivars().mirror.borrow().len();
            self.select(0..length);
        }

        // The selection the field draws is the only one to show. UIKit asks
        // for these colours without documenting them.
        #[unsafe(method_id(insertionPointColor))]
        fn insertion_point_color(&self) -> Retained<UIColor> {
            UIColor::clearColor()
        }

        #[unsafe(method_id(selectionBarColor))]
        fn selection_bar_color(&self) -> Retained<UIColor> {
            UIColor::clearColor()
        }

        #[unsafe(method_id(selectionHighlightColor))]
        fn selection_highlight_color(&self) -> Retained<UIColor> {
            UIColor::clearColor()
        }

        // Of `UITextInputTraits` since iOS 17. A debug build of `objc2` panics
        // when a protocol lacks a method that is implemented for it, as this
        // one does on iOS 16.
        #[unsafe(method(inlinePredictionType))]
        fn inline_prediction_type(&self) -> UITextInlinePredictionType {
            self.configured(|field| traits::inline_prediction(field.traits.enable_inline_prediction))
        }

        #[unsafe(method_id(forwardingTargetForSelector:))]
        fn forwarding_target(&self, selector: Sel) -> Option<Retained<AnyObject>> {
            if self.is_password() {
                Some(self.password_field().into())
            } else {
                // SAFETY: forwarding to NSObject's implementation.
                unsafe { msg_send![super(self), forwardingTargetForSelector: selector] }
            }
        }
    }

    unsafe impl NSObjectProtocol for InputView {
        #[unsafe(method(respondsToSelector:))]
        fn responds_to_selector(&self, selector: Sel) -> bool {
            // iOS 17 also paints the chosen candidate in the insertion point
            // colour, which must not be clear.
            let hidden = selector == sel!(insertionPointColor) && available!(ios = 17.0);
            // SAFETY: forwarding to NSObject's implementation.
            !hidden && unsafe { msg_send![super(self), respondsToSelector: selector] }
        }

        // iOS offers to save and suggest passwords only for a `UITextField`.
        #[unsafe(method(isKindOfClass:))]
        fn is_kind_of_class(&self, class: &AnyClass) -> bool {
            // SAFETY: forwarding to NSObject's implementation.
            let kind: bool = unsafe { msg_send![super(self), isKindOfClass: class] };
            kind || (self.is_password() && std::ptr::eq(class, UITextField::class()))
        }
    }

    unsafe impl UITextInputTraits for InputView {
        #[unsafe(method(autocapitalizationType))]
        fn autocapitalization_type(&self) -> UITextAutocapitalizationType {
            self.configured(|field| traits::capitalization(field.traits.text_capitalization))
        }

        #[unsafe(method(autocorrectionType))]
        fn autocorrection_type(&self) -> UITextAutocorrectionType {
            self.configured(|field| traits::autocorrection(field.traits.autocorrect))
        }

        #[unsafe(method(spellCheckingType))]
        fn spell_checking_type(&self) -> UITextSpellCheckingType {
            self.configured(|field| traits::spell_checking(field.traits.autocorrect))
        }

        #[unsafe(method(smartQuotesType))]
        fn smart_quotes_type(&self) -> UITextSmartQuotesType {
            self.configured(|field| traits::smart_quotes(field.traits.smart_quotes_type))
        }

        #[unsafe(method(smartDashesType))]
        fn smart_dashes_type(&self) -> UITextSmartDashesType {
            self.configured(|field| traits::smart_dashes(field.traits.smart_dashes_type))
        }

        #[unsafe(method(keyboardType))]
        fn keyboard_type(&self) -> UIKeyboardType {
            self.configured(|field| traits::keyboard_type(field.input_type))
        }

        #[unsafe(method(keyboardAppearance))]
        fn keyboard_appearance(&self) -> UIKeyboardAppearance {
            self.configured(|field| traits::appearance(field.traits.keyboard_appearance))
        }

        #[unsafe(method(returnKeyType))]
        fn return_key_type(&self) -> UIReturnKeyType {
            self.configured(|field| traits::return_key(field.action))
        }

        #[unsafe(method(enablesReturnKeyAutomatically))]
        fn enables_return_key_automatically(&self) -> bool {
            false
        }

        #[unsafe(method(isSecureTextEntry))]
        fn is_secure_text_entry(&self) -> bool {
            self.configured(|field| field.obscure_text)
        }

        /// An empty name turns autofill off; none leaves it to iOS.
        #[unsafe(method_id(textContentType))]
        fn text_content_type(&self) -> Option<Retained<NSString>> {
            self.configured(|field| match field.traits.autofill_hints.as_deref() {
                None => Some(NSString::new()),
                Some([]) => None,
                Some([hint, ..]) => Some(traits::with_content_type(hint, NSString::copy)),
            })
        }
    }

    unsafe impl UIKeyInput for InputView {
        #[unsafe(method(hasText))]
        fn has_text(&self) -> bool {
            !self.ivars().mirror.borrow().is_empty()
        }

        #[unsafe(method(insertText:))]
        fn insert_text(&self, text: &NSString) {
            self.pencil_moved_on();
            let text = units(text);
            let at = {
                let mirror = self.ivars().mirror.borrow();
                mirror.marked().unwrap_or_else(|| mirror.selection()).start
            };
            self.ivars().characters.borrow_mut().insert(at, text.len());
            self.edit(|mirror| mirror.insert(&text));
        }

        #[unsafe(method(deleteBackward))]
        fn delete_backward(&self) {
            self.pencil_moved_on();
            let deleted = self.ivars().mirror.borrow_mut().delete_backward();
            if deleted {
                self.report_edit();
            }
        }
    }

    unsafe impl UITextInput for InputView {
        #[unsafe(method_id(textInRange:))]
        fn text_in_range(&self, wanted: Option<&UITextRange>) -> Option<Retained<NSString>> {
            wanted.and_then(|wanted| self.text_in(range(Some(wanted))))
        }

        #[unsafe(method(replaceRange:withText:))]
        fn replace_range(&self, replaced: Option<&UITextRange>, text: &NSString) {
            self.edit(|mirror| mirror.replace(range(replaced), &units(text)));
        }

        #[unsafe(method_id(selectedTextRange))]
        fn selected_text_range(&self) -> Option<Retained<UITextRange>> {
            let selection = self.ivars().mirror.borrow().selection();
            Some(TextRange::uikit(self.mtm(), selection))
        }

        #[unsafe(method(setSelectedTextRange:))]
        fn set_selected_text_range(&self, selected: Option<&UITextRange>) {
            if let Some(selected) = selected {
                self.select(range(Some(selected)));
                self.report_pencil_selection();
            }
        }

        #[unsafe(method_id(markedTextRange))]
        fn marked_text_range(&self) -> Option<Retained<UITextRange>> {
            let marked = self.ivars().mirror.borrow().marked();
            marked.map(|marked| TextRange::uikit(self.mtm(), marked))
        }

        #[unsafe(method_id(markedTextStyle))]
        fn marked_text_style(
            &self,
        ) -> Option<Retained<NSDictionary<NSAttributedStringKey, AnyObject>>> {
            None
        }

        #[unsafe(method(setMarkedTextStyle:))]
        fn set_marked_text_style(
            &self,
            _style: Option<&NSDictionary<NSAttributedStringKey, AnyObject>>,
        ) {
        }

        #[unsafe(method(setMarkedText:selectedRange:))]
        fn set_marked_text(&self, text: Option<&NSString>, selected: NSRange) {
            let ivars = self.ivars();
            if ivars.writing.get() != Writing::No || ivars.pencil_focus.get() != PencilFocus::None {
                return;
            }
            let text = text.map(units).unwrap_or_default();
            let selected = selected.location..selected.location.saturating_add(selected.length);
            self.edit(|mirror| mirror.set_marked(&text, selected));
        }

        /// iOS 17's inline prediction composes through this one.
        #[unsafe(method(setAttributedMarkedText:selectedRange:))]
        fn set_attributed_marked_text(
            &self,
            text: Option<&NSAttributedString>,
            selected: NSRange,
        ) {
            let text = text.map(NSAttributedString::string);
            self.setMarkedText_selectedRange(text.as_deref(), selected);
        }

        #[unsafe(method(unmarkText))]
        fn unmark_text(&self) {
            let unmarked = self.ivars().mirror.borrow_mut().unmark();
            if unmarked {
                self.report_edit();
            }
        }

        #[unsafe(method_id(beginningOfDocument))]
        fn beginning_of_document(&self) -> Retained<UITextPosition> {
            Retained::into_super(Position::at(self.mtm(), 0))
        }

        #[unsafe(method_id(endOfDocument))]
        fn end_of_document(&self) -> Retained<UITextPosition> {
            let end = self.ivars().mirror.borrow().len();
            let position = Position::new(self.mtm(), end, UITextStorageDirection::Backward);
            Retained::into_super(position)
        }

        /// The two may come swapped for Chinese, Japanese and Korean text.
        #[unsafe(method_id(textRangeFromPosition:toPosition:))]
        fn text_range(
            &self,
            from: Option<&UITextPosition>,
            to: Option<&UITextPosition>,
        ) -> Option<Retained<UITextRange>> {
            let (from, to) = (index(from), index(to));
            Some(TextRange::uikit(self.mtm(), from.min(to)..from.max(to)))
        }

        #[unsafe(method_id(positionFromPosition:offset:))]
        fn position_offset(
            &self,
            position: Option<&UITextPosition>,
            offset: NSInteger,
        ) -> Option<Retained<UITextPosition>> {
            self.moved(index(position), offset)
        }

        #[unsafe(method_id(positionFromPosition:inDirection:offset:))]
        fn position_in_direction(
            &self,
            position: Option<&UITextPosition>,
            direction: UITextLayoutDirection,
            offset: NSInteger,
        ) -> Option<Retained<UITextPosition>> {
            // Flutter moves one character forward whatever `offset` says.
            let offset = if is_backward(direction) { -offset } else { 1 };
            self.moved(index(position), offset)
        }

        #[unsafe(method(comparePosition:toPosition:))]
        fn compare_position(
            &self,
            position: Option<&UITextPosition>,
            other: Option<&UITextPosition>,
        ) -> NSComparisonResult {
            // At one offset, the end of the text before it comes first.
            let key = |position| {
                let forward = affinity(position) == UITextStorageDirection::Forward;
                (index(position), forward)
            };
            key(position).cmp(&key(other)).into()
        }

        #[unsafe(method(offsetFromPosition:toPosition:))]
        fn offset_from_position(
            &self,
            from: Option<&UITextPosition>,
            to: Option<&UITextPosition>,
        ) -> NSInteger {
            index(to).cast_signed() - index(from).cast_signed()
        }

        #[unsafe(method_id(inputDelegate))]
        fn input_delegate(&self) -> Option<Retained<ProtocolObject<dyn UITextInputDelegate>>> {
            self.ivars().input_delegate.borrow().load()
        }

        #[unsafe(method(setInputDelegate:))]
        fn set_input_delegate(&self, delegate: Option<&ProtocolObject<dyn UITextInputDelegate>>) {
            *self.ivars().input_delegate.borrow_mut() =
                delegate.map_or_else(Weak::default, Weak::new);
        }

        #[unsafe(method_id(tokenizer))]
        fn tokenizer(&self) -> Retained<ProtocolObject<dyn UITextInputTokenizer>> {
            let tokenizer = self.ivars().tokenizer.get_or_init(|| Tokenizer::new(self));
            ProtocolObject::from_retained(tokenizer.clone())
        }

        #[unsafe(method_id(positionWithinRange:farthestInDirection:))]
        fn farthest_position(
            &self,
            within: Option<&UITextRange>,
            direction: UITextLayoutDirection,
        ) -> Option<Retained<UITextPosition>> {
            let within = range(within);
            let position = if is_backward(direction) {
                Position::at(self.mtm(), within.start)
            } else {
                Position::new(self.mtm(), within.end, UITextStorageDirection::Backward)
            };
            Some(Retained::into_super(position))
        }

        #[unsafe(method_id(characterRangeByExtendingPosition:inDirection:))]
        fn character_beside(
            &self,
            position: Option<&UITextPosition>,
            direction: UITextLayoutDirection,
        ) -> Option<Retained<UITextRange>> {
            let mirror = self.ivars().mirror.borrow();
            let position = index(position);
            let character = if is_backward(direction) {
                mirror.previous(position)..position
            } else {
                position..mirror.next(position)
            };
            Some(TextRange::uikit(self.mtm(), character))
        }

        #[unsafe(method(baseWritingDirectionForPosition:inDirection:))]
        fn base_writing_direction(
            &self,
            _position: Option<&UITextPosition>,
            _direction: UITextStorageDirection,
        ) -> NSWritingDirection {
            NSWritingDirection::Natural
        }

        #[unsafe(method(setBaseWritingDirection:forRange:))]
        fn set_base_writing_direction(
            &self,
            _direction: NSWritingDirection,
            _range: Option<&UITextRange>,
        ) {
        }

        /// Where the candidate list goes, or a mark on text such as that of
        /// a correction.
        #[unsafe(method(firstRectForRange:))]
        fn first_rect(&self, wanted: Option<&UITextRange>) -> NSRect {
            let mirror = self.ivars().mirror.borrow();
            if mirror.marked().is_none() {
                // iOS 16 gives its marks a wrong height. An iPad needs the
                // rect for the pencil.
                let is_right = available!(ios = 17.0);
                if !is_right && !self.is_on_pad() {
                    return NSRect::ZERO;
                }
                let characters = self.ivars().characters.borrow();
                let line = characters.first_line(range(wanted), mirror.len(), is_right);
                return line.map_or(NSRect::ZERO, ns_rect);
            }
            let Some(mut rect) = self.ivars().caret.get() else {
                return UNKNOWN_RECT;
            };
            // The list does not show for a rect without a width.
            if rect.size.width <= 0.0 {
                rect.origin.x -= 0.1;
                rect.size.width = 0.2;
            }
            match super::host_view() {
                Some(host) => host.convertRect_toView(rect, Some(self)),
                None => rect,
            }
        }

        #[unsafe(method(caretRectForPosition:))]
        fn caret_rect(&self, position: Option<&UITextPosition>) -> NSRect {
            let mirror = self.ivars().mirror.borrow();
            let at = index(position);
            let before = at.checked_sub(1).map(|at| mirror.character_at(at).start);
            let after = (at < mirror.len()).then(|| mirror.character_at(at).start);
            let upstream = affinity(position) == UITextStorageDirection::Backward;
            let characters = self.ivars().characters.borrow();
            characters
                .caret(before, after, upstream)
                .map_or(NSRect::ZERO, ns_rect)
        }

        #[unsafe(method_id(selectionRectsForRange:))]
        fn selection_rects(
            &self,
            wanted: Option<&UITextRange>,
        ) -> Retained<NSArray<UITextSelectionRect>> {
            // The Japanese keyboard asks with ranges of UIKit's own.
            let wanted = wanted.and_then(|wanted| wanted.downcast_ref::<TextRange>());
            let rects = wanted.map(|wanted| {
                let wanted = wanted.ivars().clone();
                let has_start = wanted.start == 0;
                let characters = self.ivars().characters.borrow();
                characters
                    .in_range(wanted)
                    .enumerate()
                    .map(|(at, rect)| SelectionRect::uikit(self.mtm(), rect, has_start && at == 0))
                    .collect::<Vec<_>>()
            });
            NSArray::from_retained_slice(&rects.unwrap_or_default())
        }

        #[unsafe(method_id(closestPositionToPoint:))]
        fn closest_position(&self, point: NSPoint) -> Option<Retained<UITextPosition>> {
            let end = self.ivars().mirror.borrow().len();
            Some(self.closest(point, 0..end))
        }

        #[unsafe(method_id(closestPositionToPoint:withinRange:))]
        fn closest_position_within(
            &self,
            point: NSPoint,
            within: Option<&UITextRange>,
        ) -> Option<Retained<UITextPosition>> {
            Some(self.closest(point, range(within)))
        }

        #[unsafe(method_id(characterRangeAtPoint:))]
        fn character_at_point(&self, _point: NSPoint) -> Option<Retained<UITextRange>> {
            let mirror = self.ivars().mirror.borrow();
            let character = mirror.character_at(mirror.selection().start);
            Some(TextRange::uikit(self.mtm(), character))
        }

        #[unsafe(method_id(insertTextPlaceholderWithSize:))]
        fn insert_text_placeholder(&self, _size: NSSize) -> Retained<UITextPlaceholder> {
            self.show_placeholder(true);
            Placeholder::uikit(self.mtm())
        }

        #[unsafe(method(removeTextPlaceholder:))]
        fn remove_text_placeholder(&self, _placeholder: &UITextPlaceholder) {
            self.show_placeholder(false);
        }

        #[unsafe(method(shouldChangeTextInRange:replacementText:))]
        fn should_change_text(&self, _range: Option<&UITextRange>, text: &NSString) -> bool {
            self.ivars().mirror.borrow_mut().begin_edit();
            text.to_string() != "\n" || self.press_return()
        }

        #[unsafe(method(beginFloatingCursorAtPoint:))]
        fn begin_floating_cursor(&self, point: NSPoint) {
            self.ivars().floating_from.set(point);
            self.ivars().is_floating.set(true);
            self.float_cursor(FloatingCursorDragState::Start, point);
        }

        #[unsafe(method(updateFloatingCursorAtPoint:))]
        fn update_floating_cursor(&self, point: NSPoint) {
            self.float_cursor(FloatingCursorDragState::Update, point);
        }

        #[unsafe(method(endFloatingCursor))]
        fn end_floating_cursor(&self) {
            self.ivars().is_floating.set(false);
            let from = self.ivars().floating_from.get();
            self.float_cursor(FloatingCursorDragState::End, from);
        }

        // Dictation leaves no mark in the field while it listens.
        #[unsafe(method_id(insertDictationResultPlaceholder))]
        fn insert_dictation_placeholder(&self) -> Retained<AnyObject> {
            NSString::new().into()
        }

        #[unsafe(method(removeDictationResultPlaceholder:willInsertResult:))]
        fn remove_dictation_placeholder(&self, _placeholder: &AnyObject, _inserts: bool) {}
    }

    unsafe impl UIScribbleInteractionDelegate for InputView {
        #[unsafe(method(scribbleInteraction:shouldBeginAtLocation:))]
        fn should_begin_writing(
            &self,
            _interaction: &UIScribbleInteraction,
            _location: NSPoint,
        ) -> bool {
            true
        }

        #[unsafe(method(scribbleInteractionShouldDelayFocus:))]
        fn should_delay_focus(&self, _interaction: &UIScribbleInteraction) -> bool {
            false
        }

        #[unsafe(method(scribbleInteractionWillBeginWriting:))]
        fn will_begin_writing(&self, _interaction: &UIScribbleInteraction) {
            self.ivars().writing.set(Writing::Yes);
            defer(|shell| shell.engine.handwriting(HandwritingEvent::Writing(true)));
        }

        #[unsafe(method(scribbleInteractionDidFinishWriting:))]
        fn did_finish_writing(&self, _interaction: &UIScribbleInteraction) {
            self.ivars().writing.set(Writing::Ending);
            defer(|shell| shell.engine.handwriting(HandwritingEvent::Writing(false)));
        }
    }
);

/// How a field without the keyboard looks to iOS.
fn without_keyboard(
    input_type: TextInputType,
    obscure_text: bool,
    traits: TextInputTraits,
) -> TextInputConfiguration {
    TextInputConfiguration {
        client: TextInputClientId::new(0),
        input_type,
        action: TextInputAction::Unspecified,
        multiline: false,
        enabled: true,
        read_only: false,
        obscure_text,
        traits,
    }
}

const fn is_backward(direction: UITextLayoutDirection) -> bool {
    matches!(
        direction,
        UITextLayoutDirection::Left | UITextLayoutDirection::Up
    )
}

impl InputView {
    pub(super) fn new(
        mtm: MainThreadMarker,
        configuration: TextInputConfiguration,
    ) -> Retained<Self> {
        let this: Allocated<Self> = mtm.alloc();
        let this = this.set_ivars(InputIvars {
            client: Cell::new(Some(configuration.client)),
            autofill: Cell::new(None),
            beside_password: Cell::new(false),
            configuration: RefCell::new(configuration),
            mirror: RefCell::default(),
            input_delegate: RefCell::default(),
            tokenizer: OnceCell::new(),
            interaction: OnceCell::new(),
            menu: OnceCell::new(),
            no_keyboard: OnceCell::new(),
            password_field: OnceCell::new(),
            caret: Cell::new(None),
            floating_from: Cell::new(NSPoint::ZERO),
            is_floating: Cell::new(false),
            characters: RefCell::default(),
            laid_out: RefCell::default(),
            field_size: Cell::new(None),
            writing: Cell::default(),
            pencil_focus: Cell::default(),
            is_visible: Cell::new(false),
            report_restore: Cell::new(false),
            resigned_by_app: Cell::new(false),
            readable: Cell::new(false),
        });
        // SAFETY: `initWithFrame:` is UIView's designated initializer.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        view.setMultipleTouchEnabled(true);
        view.show_to_autofill();
        let scribble =
            UIScribbleInteraction::initWithDelegate(mtm.alloc(), ProtocolObject::from_ref(&*view));
        view.addInteraction(ProtocolObject::from_ref(&*scribble));
        view
    }

    /// A view that only holds a text, for a reader.
    pub(crate) fn inactive(mtm: MainThreadMarker) -> Retained<Self> {
        let view = Self::new(
            mtm,
            without_keyboard(TextInputType::Text, false, TextInputTraits::default()),
        );
        view.retire();
        view
    }

    /// A view for a field of a form, which has no keyboard yet.
    pub(super) fn for_autofill(mtm: MainThreadMarker, field: &AutofillField) -> Retained<Self> {
        let view = Self::inactive(mtm);
        view.ivars().autofill.set(Some(field.id));
        view
    }

    pub(super) fn autofill_id(&self) -> Option<AutofillFieldId> {
        self.ivars().autofill.get()
    }

    /// Takes the settings and the text of a field that has no keyboard.
    pub(super) fn show_field(&self, field: AutofillField, beside_password: bool) {
        self.ivars().beside_password.set(beside_password);
        self.reconfigure(without_keyboard(
            field.input_type,
            field.obscure_text,
            field.traits,
        ));
        self.show_to_autofill();
        self.set_state(&TextInputState {
            selection_start: field.text.len(),
            selection_end: field.text.len(),
            composing: None,
            text: field.text,
        });
    }

    /// Connects the field, which takes the keyboard next.
    pub(super) fn connect(&self, configuration: TextInputConfiguration, beside_password: bool) {
        self.ivars().beside_password.set(beside_password);
        self.ivars().client.set(Some(configuration.client));
        self.reconfigure(configuration);
        self.show_to_autofill();
    }

    pub(super) fn client(&self) -> Option<TextInputClientId> {
        self.ivars().client.get()
    }

    /// Changes what the field asks of the keyboard, in place.
    pub(super) fn reconfigure(&self, configuration: TextInputConfiguration) {
        if *self.ivars().configuration.borrow() == configuration {
            return;
        }
        self.ivars().configuration.replace(configuration);
        self.show_to_autofill();
        self.reloadInputViews();
    }

    /// Whether password managers and other autofill look at this view.
    pub(super) fn is_autofillable(&self) -> bool {
        self.configured(|field| field.traits.autofill_hints.is_some() || field.obscure_text)
    }

    /// Autofill passes over a view without a size.
    pub(super) fn show_to_autofill(&self) {
        self.ivars().is_visible.set(self.is_autofillable());
        self.lay_out();
    }

    /// Keeps the view of an earlier form out of the present one.
    pub(super) fn hide_from_autofill(&self) {
        self.ivars().is_visible.set(false);
        self.ivars().field_size.set(None);
        self.lay_out();
    }

    fn lay_out(&self) {
        let side = if self.ivars().is_visible.get() {
            1.0
        } else {
            0.0
        };
        let size = self.ivars().field_size.get();
        let size = size.unwrap_or(NSSize::new(side, side));
        self.setFrame(NSRect::new(NSPoint::ZERO, size));
    }

    /// Takes the places of the characters after a frame. Returns the size the
    /// view's parent should have at the field, if it belongs there.
    pub(super) fn follow(&self, geometry: &TextInputGeometry) -> Option<NSSize> {
        let ivars = self.ivars();
        if let Some(characters) = &geometry.characters
            && !ivars
                .laid_out
                .borrow()
                .as_ref()
                .is_some_and(|known| Rc::ptr_eq(known, characters))
        {
            ivars.characters.borrow_mut().set(characters);
            ivars.laid_out.replace(Some(characters.clone()));
        }
        if self.is_on_pad() {
            // The pencil writes where the view is.
            let size = ns_rect(incular_core::Rect::from_origin_size(
                Offset::ZERO,
                geometry.size,
            ))
            .size;
            if ivars.field_size.replace(Some(size)) != Some(size) {
                // SAFETY: a plain property write on the main thread.
                unsafe { self.setTintColor(Some(&UIColor::clearColor())) };
                self.lay_out();
            }
            Some(size)
        } else {
            // iOS 17 draws the marks of its corrections there.
            available!(ios = 17.0).then_some(NSSize::ZERO)
        }
    }

    fn is_on_pad(&self) -> bool {
        // SAFETY: a plain property read on the main thread.
        unsafe { self.traitCollection().userInterfaceIdiom() == UIUserInterfaceIdiom::Pad }
    }

    pub(super) fn pencil_focus(&self) -> PencilFocus {
        self.ivars().pencil_focus.get()
    }

    pub(super) fn set_pencil_focus(&self, focus: PencilFocus) {
        self.ivars().pencil_focus.set(focus);
    }

    /// Text or a touch arrived, which ends what the pencil did before.
    fn pencil_moved_on(&self) {
        self.ivars().pencil_focus.set(PencilFocus::None);
        self.end_writing();
    }

    fn end_writing(&self) {
        if self.ivars().writing.get() == Writing::Ending {
            self.ivars().writing.set(Writing::No);
        }
    }

    /// The toolbar follows a selection the pencil made.
    fn report_pencil_selection(&self) {
        let ivars = self.ivars();
        let by_pencil =
            ivars.writing.get() != Writing::No || ivars.pencil_focus.get() == PencilFocus::Given;
        if by_pencil
            && !ivars.mirror.borrow().selection().is_empty()
            && let Some(client) = ivars.client.get()
        {
            defer(|shell| shell.engine.handwriting(HandwritingEvent::Selected(client)));
        }
        self.end_writing();
    }

    fn show_placeholder(&self, shown: bool) {
        if let Some(client) = self.ivars().client.get() {
            defer(|shell| {
                shell
                    .engine
                    .handwriting(HandwritingEvent::Placeholder { client, shown })
            });
        }
    }

    /// The position `by` characters from `position`, if the text has one.
    fn moved(&self, position: usize, by: NSInteger) -> Option<Retained<UITextPosition>> {
        let moved = self.ivars().mirror.borrow().offset(position, by)?;
        Some(Retained::into_super(Position::at(self.mtm(), moved)))
    }

    fn closest(&self, point: NSPoint, within: Range<usize>) -> Retained<UITextPosition> {
        let ivars = self.ivars();
        // The floating cursor is less exact than a pencil.
        let slack = if ivars.is_floating.get() { 10.0 } else { 1.0 };
        let point = Offset::new(point.x as f32, point.y as f32);
        let found = ivars
            .characters
            .borrow()
            .closest(point, within.clone(), slack);
        let position = if let Some((position, upstream)) = found {
            let affinity = if upstream {
                UITextStorageDirection::Backward
            } else {
                UITextStorageDirection::Forward
            };
            Position::new(self.mtm(), position, affinity)
        } else {
            let caret = ivars.mirror.borrow().selection().start;
            Position::at(self.mtm(), caret.max(within.start).min(within.end))
        };
        Retained::into_super(position)
    }

    /// Cuts the view off from the runtime. UIKit resets an input method's
    /// state when the view changes, so each field gets its own.
    pub(super) fn retire(&self) {
        self.ivars().readable.set(false);
        self.ivars().client.set(None);
        self.ivars().report_restore.set(false);
        self.pencil_moved_on();
    }

    /// Lets VoiceOver say what is typed, for which the view needs a size. A
    /// view that is new on a page would draw the reader's focus, so it waits.
    pub(crate) fn make_readable(&self) {
        self.ivars().is_visible.set(true);
        self.lay_out();
        if self.ivars().readable.get() {
            return;
        }
        // SAFETY: the selector takes one object argument, which may be nil,
        // and the run loop retains the view until then.
        unsafe {
            let _: () = msg_send![
                self,
                performSelector: sel!(becomeReadable:),
                withObject: std::ptr::null::<AnyObject>(),
                afterDelay: READABLE_DELAY
            ];
        }
    }

    /// Forgets the text, which keeps iOS from offering to save it.
    pub(super) fn forget_text(&self) {
        self.ivars().mirror.replace(TextMirror::default());
    }

    pub(super) fn take_keyboard(&self) {
        self.ivars().report_restore.set(false);
        self.becomeFirstResponder();
    }

    pub(super) fn release_keyboard(&self) {
        self.ivars().report_restore.set(false);
        self.ivars().resigned_by_app.set(true);
        self.resignFirstResponder();
        self.ivars().resigned_by_app.set(false);
    }

    /// Shows the system's menu around `target`, in this view's coordinates.
    pub(super) fn show_menu(&self, target: NSRect, items: Vec<SystemContextMenuEntry>) {
        self.ivars()
            .menu
            .get_or_init(|| EditMenu::new(self))
            .show(target, items);
    }

    pub(super) fn hide_menu(&self) {
        if let Some(menu) = self.ivars().menu.get() {
            menu.hide();
        }
    }

    pub(super) fn selected_text(&self) -> String {
        let mirror = self.ivars().mirror.borrow();
        mirror.text_in(mirror.selection())
    }

    pub(super) fn caret(&self) -> Option<NSRect> {
        self.ivars().caret.get()
    }

    pub(super) fn set_caret(&self, rect: NSRect) {
        self.ivars().caret.set(Some(rect));
    }

    /// Takes the field's value after the app changed it, and tells the input
    /// method what moved.
    pub(crate) fn set_state(&self, state: &TextInputState) {
        let ivars = self.ivars();
        // UIKit sometimes clears the delegate; an interaction sets a new one.
        let lost_delegate = self.isFirstResponder() && self.inputDelegate().is_none();
        if lost_delegate {
            let interaction = ivars.interaction.get_or_init(|| {
                let interaction = UITextInteraction::textInteractionForMode(
                    UITextInteractionMode::Editable,
                    self.mtm(),
                );
                // SAFETY: the view adopts `UITextInput` as the property needs,
                // and the reference is weak.
                unsafe { interaction.setTextInput(Some(self)) };
                interaction
            });
            self.addInteraction(ProtocolObject::from_ref(&**interaction));
        }

        let mut mirror = ivars.mirror.borrow().clone();
        let change = mirror.set_state(state);
        let delegate = self.inputDelegate();
        let input: &ProtocolObject<dyn UITextInput> = ProtocolObject::from_ref(self);
        if let Some(delegate) = &delegate {
            if change.text {
                delegate.textWillChange(Some(input));
            }
            if change.selection {
                delegate.selectionWillChange(Some(input));
            }
        }
        ivars.mirror.replace(mirror);
        if let Some(delegate) = &delegate {
            if change.selection {
                delegate.selectionDidChange(Some(input));
            }
            if change.text {
                delegate.textDidChange(Some(input));
            }
        }

        if lost_delegate && let Some(interaction) = ivars.interaction.get() {
            self.removeInteraction(ProtocolObject::from_ref(&**interaction));
        }
    }

    fn configured<R>(&self, read: impl FnOnce(&TextInputConfiguration) -> R) -> R {
        read(&self.ivars().configuration.borrow())
    }

    fn is_password(&self) -> bool {
        self.ivars().beside_password.get()
            || self.configured(|field| traits::is_password(field.obscure_text, &field.traits))
    }

    fn password_field(&self) -> Retained<UITextField> {
        self.ivars()
            .password_field
            .get_or_init(|| UITextField::new(self.mtm()))
            .clone()
    }

    fn text_in(&self, wanted: Range<usize>) -> Option<Retained<NSString>> {
        const NOT_FOUND: usize = isize::MAX as usize;
        (wanted.start != NOT_FOUND)
            .then(|| NSString::from_str(&self.ivars().mirror.borrow().text_in(wanted)))
    }

    /// Reports the return key, and tells whether it types a line break.
    fn press_return(&self) -> bool {
        let action = self.configured(|field| field.action);
        let types_break = traits::return_key(action) == UIReturnKeyType::Default;
        if let Some(client) = self.ivars().client.get() {
            self.send(PlatformEvent::TextInputActionForClient {
                client,
                action: if types_break {
                    TextInputAction::Newline
                } else {
                    action
                },
            });
        }
        types_break
    }

    fn copy_selection(&self) {
        let text = NSString::from_str(&self.selected_text());
        // SAFETY: a plain property write on the main thread.
        unsafe { UIPasteboard::generalPasteboard().setString(Some(&text)) };
    }

    fn delete_selection(&self) {
        self.edit(|mirror| mirror.replace(mirror.selection(), &[]));
    }

    fn select(&self, range: Range<usize>) {
        if self.configured(|field| field.traits.enable_interactive_selection) {
            self.edit(|mirror| mirror.set_selection(range));
        }
    }

    fn edit(&self, edit: impl FnOnce(&mut TextMirror)) {
        edit(&mut self.ivars().mirror.borrow_mut());
        self.report_edit();
    }

    fn report_edit(&self) {
        let state = self.ivars().mirror.borrow().state();
        if let Some(client) = self.ivars().client.get() {
            self.send(PlatformEvent::TextEditingStateForClient { client, state });
        } else if let Some(field) = self.ivars().autofill.get() {
            // A password manager fills the whole form.
            defer(|shell| {
                shell.engine.autofill(vec![(field, state.text.to_string())]);
            });
        }
    }

    fn float_cursor(&self, state: FloatingCursorDragState, point: NSPoint) {
        if self.ivars().client.get().is_none() {
            return;
        }
        let from = self.ivars().floating_from.get();
        let offset = Offset::new((point.x - from.x) as f32, (point.y - from.y) as f32);
        defer(|shell| {
            shell
                .engine
                .floating_cursor(FlutterFloatingCursorPoint { state, offset });
        });
    }

    /// Asks the runtime whether the field UIKit gave the keyboard back to
    /// still wants it.
    fn report_restored_focus(&self) {
        let Some(client) = self.ivars().client.get() else {
            return;
        };
        let accepted = defer(|shell| shell.engine.restore_text_input_focus(client));
        if accepted == Some(false) {
            super::release_later(client);
        }
    }

    fn send(&self, event: PlatformEvent) {
        defer(|shell| shell.engine.platform_event(event));
    }
}
