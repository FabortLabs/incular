//! Objective-C NSTextInputClient overrides on the owned Winit view only.

use super::{Attachment, EVENTS, KeyPress, VIEWS, WAKE, address, state, use_winit};
use incular_core::{ImeEvent, InputEvent};
use incular_platform::{PlatformEvent, TextInputState};
use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel},
    sel,
};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSView};
use objc2_foundation::{NSAttributedString, NSNotFound, NSRange, NSRect, NSString};

pub(super) fn register(builder: &mut ClassBuilder) {
    // SAFETY: signatures exactly match NSResponder/NSTextInputClient.
    // No ivars, global method changes or deallocation override.
    unsafe {
        builder.add_method(sel!(keyDown:), key_down as extern "C" fn(_, _, _));
        builder.add_method(
            sel!(doCommandBySelector:),
            do_command as extern "C" fn(_, _, _),
        );
        builder.add_method(
            sel!(insertText:replacementRange:),
            insert_text as extern "C" fn(_, _, _, _),
        );
        builder.add_method(
            sel!(setMarkedText:selectedRange:replacementRange:),
            set_marked_text as extern "C" fn(_, _, _, _, _),
        );
        builder.add_method(sel!(unmarkText), unmark_text as extern "C" fn(_, _));
        builder.add_method(
            sel!(selectedRange),
            selected_range as extern "C" fn(_, _) -> _,
        );
        builder.add_method(sel!(markedRange), marked_range as extern "C" fn(_, _) -> _);
        builder.add_method(
            sel!(hasMarkedText),
            has_marked_text as extern "C" fn(_, _) -> _,
        );
        builder.add_method(
            sel!(attributedSubstringForProposedRange:actualRange:),
            attributed_substring as extern "C" fn(_, _, _, _) -> _,
        );
        builder.add_method(
            sel!(firstRectForCharacterRange:actualRange:),
            first_rect as extern "C" fn(_, _, _, _) -> _,
        );
        builder.add_method(
            sel!(characterIndexForPoint:),
            character_index as extern "C" fn(_, _, _) -> _,
        );
    }
}

fn original(_view: &AnyObject) -> &'static AnyClass {
    // The only instances with these methods are the subclass we register.
    AnyClass::get(c"IncularTextInputView")
        .and_then(AnyClass::superclass)
        .expect("text input view has Winit superclass")
}

pub(super) fn active(view: &AnyObject) -> bool {
    let Some(view) = view.downcast_ref::<NSView>() else {
        return false;
    };
    // Only the key window's actual focused native responder may expose data.
    view.window().is_some_and(|window| {
        window.isKeyWindow()
            && window.firstResponder().is_some_and(|responder| {
                Retained::as_ptr(&responder).addr() == std::ptr::from_ref(view).addr()
            })
    })
}

fn with_state<T>(view: &AnyObject, f: impl FnOnce(&TextInputState) -> T) -> Option<T> {
    if !active(view) {
        return None;
    }
    VIEWS.with_borrow(|views| {
        let host = views.get(&address(view))?;
        if host.discarding || host.needs_discard {
            return None;
        }
        let attachment = host.attachment.as_ref()?;
        if !attachment.shown {
            return None;
        }
        Some(f(attachment.snapshot.as_ref()?))
    })
}

fn queue(
    view: &AnyObject,
    f: impl FnOnce(&mut Attachment) -> Option<(incular_platform::TextInputReplacement, TextInputState)>,
) {
    if !active(view) {
        return;
    }
    let event = VIEWS.with_borrow_mut(|views| {
        let host = views.get_mut(&address(view))?;
        if host.discarding || host.needs_discard {
            return None;
        }
        let attachment = host.attachment.as_mut()?;
        if !attachment.shown {
            return None;
        }
        let (replacement, next) = f(attachment)?;
        attachment.snapshot = Some(next);
        Some((
            attachment.editor,
            PlatformEvent::TextInputReplacementForClient {
                client: attachment.client,
                replacement: Box::new(replacement),
            },
        ))
    });
    if let Some(event) = event {
        EVENTS.with_borrow_mut(|events| events.push(event));
        if let Some(wake) = WAKE.with_borrow(Clone::clone) {
            wake();
        }
    }
}

extern "C" fn key_down(view: &AnyObject, _: Sel, event: &NSEvent) {
    if with_state(view, |_| ()).is_none() {
        // A private editor uses Winit's existing key/IME path. Count only
        // this owned responder's keyDown so asynchronous insertText is not
        // mistaken for the ordinary key's text.
        let private = VIEWS.with_borrow_mut(|views| {
            let attachment = views.get_mut(&address(view))?.attachment.as_mut()?;
            if !attachment.private_input {
                return None;
            }
            attachment.winit_key_depth = attachment.winit_key_depth.saturating_add(1);
            Some((attachment.editor, attachment.client))
        });
        // SAFETY: original Winit NSResponder selector and ABI.
        unsafe {
            let _: () = msg_send![super(view, original(view)), keyDown: event];
        }
        if let Some(private) = private {
            VIEWS.with_borrow_mut(|views| {
                if let Some(attachment) = views
                    .get_mut(&address(view))
                    .and_then(|v| v.attachment.as_mut())
                    && (attachment.editor, attachment.client) == private
                {
                    attachment.winit_key_depth = attachment.winit_key_depth.saturating_sub(1);
                }
            });
        }
        return;
    }
    let key_text = event.characters().and_then(|s| unicode(&s));
    let before = with_state(view, |s| state::marked(s).is_some()).unwrap_or(false);
    VIEWS.with_borrow_mut(|views| {
        if let Some(attachment) = views
            .get_mut(&address(view))
            .and_then(|v| v.attachment.as_mut())
        {
            attachment.keys.push(KeyPress {
                text: key_text,
                output: state::KeyOutput::default(),
            });
        }
    });
    // NSTextInputContext reports whether it consumed the key even when the
    // IME didn't produce a text callback (for example candidate navigation).
    // Flutter's pinned macOS plugin uses this same handleEvent contract.
    let handled = view
        .downcast_ref::<NSView>()
        .and_then(NSView::inputContext)
        .is_some_and(|context| context.handleEvent(event));
    let output = VIEWS.with_borrow_mut(|views| {
        views
            .get_mut(&address(view))
            .and_then(|v| v.attachment.as_mut())?
            .keys
            .pop()
            .map(|key| key.output)
    });
    let after = with_state(view, |s| state::marked(s).is_some()).unwrap_or(false);
    let modifiers = event.modifierFlags();
    let key_equivalent =
        modifiers.intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Control);
    if output.is_some_and(|output| output.forward(handled, before || after, key_equivalent)) {
        // SAFETY: original Winit keyDown; Winit IME is disabled for this
        // attachment, so this does not interpret the key a second time.
        unsafe {
            let _: () = msg_send![super(view, original(view)), keyDown: event];
        }
    }
}

extern "C" fn do_command(view: &AnyObject, _: Sel, command: Sel) {
    if with_state(view, |_| ()).is_none() {
        // SAFETY: original Winit NSTextInputClient selector and ABI.
        unsafe {
            let _: () = msg_send![super(view, original(view)), doCommandBySelector:command];
        }
        return;
    }
    // Commands (Return, Tab, Delete, arrows, shortcuts) should still follow
    // the framework's key handling. Only a no-op is not a command.
    if command != sel!(noop:) {
        VIEWS.with_borrow_mut(|views| {
            if let Some(key) = views
                .get_mut(&address(view))
                .and_then(|v| v.attachment.as_mut())
                .and_then(|a| a.keys.last_mut())
            {
                key.output.command = true;
            }
        });
    }
}

fn unicode(text: &NSString) -> Option<String> {
    // NSString can hold unpaired surrogates and embedded NULs. Read exact
    // UTF-16 instead of a C string, and reject invalid Unicode.
    let length = text.length();
    if length == 0 {
        return Some(String::new());
    }
    let mut stack = [0_u16; 32];
    let mut heap;
    let units = if length <= stack.len() {
        &mut stack[..length]
    } else {
        heap = Vec::new();
        heap.try_reserve_exact(length).ok()?;
        heap.resize(length, 0);
        &mut heap[..]
    };
    // SAFETY: nonempty buffer has exactly NSString.length() elements, and
    // the requested range is the complete immutable AppKit string.
    unsafe {
        text.getCharacters_range(
            std::ptr::NonNull::new(units.as_mut_ptr())?,
            NSRange::new(0, length),
        );
    }
    String::from_utf16(units).ok()
}

fn string(object: &AnyObject) -> Option<String> {
    if let Some(string) = object.downcast_ref::<NSString>() {
        return unicode(string);
    }
    unicode(&object.downcast_ref::<NSAttributedString>()?.string())
}

fn range(range: NSRange) -> Option<Option<(usize, usize)>> {
    if range.location == NSNotFound as usize {
        return Some(None);
    }
    Some(Some((
        range.location,
        range.location.checked_add(range.length)?,
    )))
}

extern "C" fn insert_text(view: &AnyObject, _: Sel, text: &AnyObject, replacement: NSRange) {
    if with_state(view, |_| ()).is_none() {
        if !use_winit(view) {
            return;
        }
        // SAFETY: Winit's original NSTextInputClient hasMarkedText selector.
        let marked: Bool = unsafe { msg_send![super(view, original(view)), hasMarkedText] };
        let private = if active(view) {
            VIEWS.with_borrow(|views| {
                let attachment = views.get(&address(view))?.attachment.as_ref()?;
                (attachment.shown
                    && attachment.private_input
                    && state::private_insertion_allowed(
                        attachment.winit_key_depth != 0,
                        marked.as_bool(),
                        replacement.location == NSNotFound as usize,
                    ))
                .then_some((attachment.editor, attachment.client))
            })
        } else {
            None
        };
        // SAFETY: original Winit NSTextInputClient method and ABI. It
        // handles marked commits, and ordinary keyDown generates key text.
        unsafe {
            let _: () = msg_send![super(view, original(view)), insertText:text, replacementRange:replacement];
        }
        // Winit drops unmarked asynchronous text (0.30.13). No surrounding
        // password state is read, retained, or transmitted in this path.
        if let Some((editor, client)) = private
            && let Some(text) = string(text).filter(|text| state::direct_plain_text(text))
        {
            EVENTS.with_borrow_mut(|events| {
                events.push((
                    editor,
                    PlatformEvent::TextInputForClient {
                        client,
                        input: InputEvent::Ime(ImeEvent::Commit(text)),
                    },
                ))
            });
            if let Some(wake) = WAKE.with_borrow(Clone::clone) {
                wake();
            }
        }
        return;
    }
    let text = string(text);
    let explicit = range(replacement);
    queue(view, |attachment| {
        let snapshot = attachment.snapshot.as_ref()?;
        if let Some(key) = attachment.keys.last_mut() {
            if text.as_deref().is_some_and(|text| {
                state::forward_plain_key(
                    key.text.as_deref(),
                    text,
                    explicit != Some(None) || key.output.edited,
                    state::marked(snapshot).is_some(),
                )
            }) {
                key.output.plain = true;
                return None;
            }
            if explicit == Some(None)
                && state::marked(snapshot).is_none()
                && text
                    .as_deref()
                    .is_some_and(|text| !state::direct_plain_text(text))
            {
                key.output.command = true;
                return None;
            }
            // Even a malformed native replacement must not turn into a
            // second ordinary key insertion.
            key.output.edited = true;
        }
        let text = text?;
        if explicit == Some(None)
            && state::marked(snapshot).is_none()
            && !state::direct_plain_text(&text)
        {
            return None;
        }
        state::edit(snapshot, explicit?, text, None)
    });
}

extern "C" fn set_marked_text(
    view: &AnyObject,
    _: Sel,
    text: &AnyObject,
    selected: NSRange,
    replacement: NSRange,
) {
    if with_state(view, |_| ()).is_none() {
        if !use_winit(view) {
            return;
        }
        // SAFETY: original Winit NSTextInputClient method and ABI.
        unsafe {
            let _: () = msg_send![super(view, original(view)), setMarkedText:text, selectedRange:selected, replacementRange:replacement];
        }
        return;
    }
    let text = string(text);
    queue(view, |attachment| {
        if let Some(key) = attachment.keys.last_mut() {
            key.output.edited = true;
        }
        let text = text?;
        let length = text.encode_utf16().count();
        let selection = range(selected)?.unwrap_or((length, length));
        state::edit(
            attachment.snapshot.as_ref()?,
            range(replacement)?,
            text,
            Some(selection),
        )
    });
}

extern "C" fn unmark_text(view: &AnyObject, _: Sel) {
    if with_state(view, |_| ()).is_none() {
        if !use_winit(view) {
            return;
        }
        // SAFETY: originally implemented by Winit.
        unsafe {
            let _: () = msg_send![super(view, original(view)), unmarkText];
        }
        return;
    }
    queue(view, |attachment| {
        let edit = state::unmark(attachment.snapshot.as_ref()?)?;
        if let Some(key) = attachment.keys.last_mut() {
            key.output.edited = true;
        }
        Some(edit)
    });
}

fn nsrange(range: Option<(usize, usize)>) -> NSRange {
    range.map_or(NSRange::new(NSNotFound as usize, 0), |(a, b)| {
        NSRange::new(a, b - a)
    })
}

extern "C" fn selected_range(view: &AnyObject, _: Sel) -> NSRange {
    nsrange(with_state(view, state::selection).flatten())
}

extern "C" fn marked_range(view: &AnyObject, _: Sel) -> NSRange {
    with_state(view, |s| nsrange(state::marked(s))).unwrap_or_else(|| {
        if !use_winit(view) {
            return nsrange(None);
        }
        // SAFETY: original Winit NSTextInputClient method.
        unsafe { msg_send![super(view, original(view)), markedRange] }
    })
}

extern "C" fn has_marked_text(view: &AnyObject, _: Sel) -> Bool {
    with_state(view, |s| Bool::new(state::marked(s).is_some())).unwrap_or_else(|| {
        if !use_winit(view) {
            return Bool::NO;
        }
        // SAFETY: original Winit NSTextInputClient method.
        unsafe { msg_send![super(view, original(view)), hasMarkedText] }
    })
}

extern "C" fn attributed_substring(
    view: &AnyObject,
    _: Sel,
    proposed: NSRange,
    actual: *mut NSRange,
) -> *mut NSAttributedString {
    let Some(snapshot) = with_state(view, Clone::clone) else {
        return std::ptr::null_mut();
    };
    let Some((text, range)) = state::substring(&snapshot, proposed.location, proposed.length)
    else {
        return std::ptr::null_mut();
    };
    let text = NSAttributedString::from_nsstring(&NSString::from_str(text));
    if !actual.is_null() {
        // SAFETY: AppKit supplies either null or an NSRange out parameter.
        unsafe {
            actual.write(nsrange(Some(range)));
        }
    }
    // SAFETY: selector is not in a retained method family; caller receives
    // an autoreleased object, just like the NSTextInputClient declaration.
    Retained::autorelease_return(text)
}

extern "C" fn first_rect(
    view: &AnyObject,
    _: Sel,
    proposed: NSRange,
    actual: *mut NSRange,
) -> NSRect {
    if !actual.is_null()
        && let Some(Some((caret, _))) = with_state(view, state::selection)
    {
        // SAFETY: optional writable NSRange out parameter. Winit supplies
        // the actual caret rectangle, not arbitrary substring geometry.
        unsafe {
            actual.write(NSRange::new(caret, 0));
        }
    }
    // SAFETY: original Winit handles converting caret to screen coordinates.
    unsafe {
        msg_send![super(view, original(view)), firstRectForCharacterRange:proposed, actualRange:std::ptr::null_mut::<NSRange>()]
    }
}

extern "C" fn character_index(view: &AnyObject, _: Sel, point: objc2_foundation::NSPoint) -> usize {
    if use_winit(view) {
        // SAFETY: original Winit NSTextInputClient selector and ABI.
        return unsafe { msg_send![super(view, original(view)), characterIndexForPoint:point] };
    }
    // No arbitrary point-to-document query from Winit. Do not pretend the
    // beginning of the document was hit.
    NSNotFound as usize
}
