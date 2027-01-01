//! Text that AppKit inserts without a key press.
//!
//! The emoji viewer and dictation send the focused view
//! `insertText:replacementRange:`. Winit's view takes the text only while an
//! input method composes, because a key press brings its own text, and drops
//! it otherwise. The view's class gets this module's methods around Winit's,
//! which deliver the dropped text as the commit of an input method.

use crate::inserted_text::Insertion;
use incular_core::{ImeEvent, InputEvent};
use objc2::{
    ClassType, msg_send,
    runtime::{AnyClass, AnyObject, Imp, Sel},
    sel,
};
use objc2_app_kit::NSView;
use objc2_foundation::{NSAttributedString, NSRange, NSString};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    sync::Arc,
};
use winit::window::{Window, WindowId};

type Wake = Arc<dyn Fn() + Send + Sync>;
type KeyDown = unsafe extern "C-unwind" fn(&AnyObject, Sel, &AnyObject);
type InsertText = unsafe extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, NSRange);

/// Winit's own methods.
#[derive(Clone, Copy)]
struct WinitMethods {
    key_down: KeyDown,
    insert_text: InsertText,
}

thread_local! {
    static WINIT: Cell<Option<WinitMethods>> = const { Cell::new(None) };
    /// The `keyDown:` calls that have not returned.
    static KEY_PRESSES: Cell<u32> = const { Cell::new(0) };
    /// The windows of the views that have had a text field, by view address.
    static WINDOWS: RefCell<HashMap<usize, WindowId>> = RefCell::default();
    static INSERTED: RefCell<Vec<(WindowId, InputEvent)>> = const { RefCell::new(Vec::new()) };
    static WAKE: RefCell<Option<Wake>> = const { RefCell::new(None) };
}

/// Calls `wake` when there is text to take.
pub(crate) fn start_watch(wake: Wake) {
    WAKE.set(Some(wake));
}

/// A text field of `window` takes text from now on.
pub(crate) fn observe(window: &Window) {
    let Some(view) = crate::content_view(window) else {
        return;
    };
    let view: &AnyObject = &view;
    WINDOWS.with_borrow_mut(|windows| windows.insert(address(view), window.id()));
    install(view.class());
}

pub(crate) fn window_destroyed(window: &Window) {
    let closed = window.id();
    WINDOWS.with_borrow_mut(|windows| windows.retain(|_, window| *window != closed));
}

/// The text inserted since the last call.
pub(crate) fn take_events() -> Vec<(WindowId, InputEvent)> {
    INSERTED.take()
}

fn address(view: &AnyObject) -> usize {
    std::ptr::from_ref(view).addr()
}

/// Puts this module's methods in front of those of Winit's view class, once.
fn install(class: &AnyClass) {
    if WINIT.get().is_some() {
        return;
    }
    let (Some(key_down), Some(insert_text)) = (
        class.instance_method(sel!(keyDown:)),
        class.instance_method(sel!(insertText:replacementRange:)),
    ) else {
        return;
    };
    // An inherited method belongs to every view of the process.
    let inherited = NSView::class().instance_method(sel!(keyDown:));
    if inherited.is_some_and(|inherited| std::ptr::eq(inherited, key_down)) {
        return;
    }
    let (new_key_down, new_insert_text): (KeyDown, InsertText) = (on_key_down, on_insert_text);
    // SAFETY: both types spell out the signatures that AppKit documents for
    // these selectors, and which Winit's methods therefore have: an object, and
    // an object and an `NSRange`, after self and the selector, and no result.
    // This is the main thread, the only one on which AppKit calls a view, so
    // no call runs between the two replacements.
    unsafe {
        WINIT.set(Some(WinitMethods {
            key_down: std::mem::transmute::<Imp, KeyDown>(key_down.implementation()),
            insert_text: std::mem::transmute::<Imp, InsertText>(insert_text.implementation()),
        }));
        key_down.set_implementation(std::mem::transmute::<KeyDown, Imp>(new_key_down));
        insert_text.set_implementation(std::mem::transmute::<InsertText, Imp>(new_insert_text));
    }
}

/// Counts a key press until it is dropped.
struct KeyPress;

impl KeyPress {
    fn begin() -> Self {
        KEY_PRESSES.set(KEY_PRESSES.get() + 1);
        Self
    }
}

impl Drop for KeyPress {
    fn drop(&mut self) {
        KEY_PRESSES.set(KEY_PRESSES.get() - 1);
    }
}

extern "C-unwind" fn on_key_down(view: &AnyObject, selector: Sel, event: &AnyObject) {
    let Some(winit) = WINIT.get() else {
        return;
    };
    let _press = KeyPress::begin();
    // SAFETY: the method that this one replaced, with the same arguments.
    unsafe { (winit.key_down)(view, selector, event) };
}

extern "C-unwind" fn on_insert_text(
    view: &AnyObject,
    selector: Sel,
    text: &AnyObject,
    replacement: NSRange,
) {
    let Some(winit) = WINIT.get() else {
        return;
    };
    // SAFETY: `NSTextInputClient` declares this method, which Winit's view
    // implements, without arguments and with a `BOOL` result.
    let ends_composition: bool = unsafe { msg_send![view, hasMarkedText] };
    // SAFETY: the method that this one replaced, with the same arguments.
    unsafe { (winit.insert_text)(view, selector, text, replacement) };

    // `NSNotFound` as the location stands for the caret.
    let not_found = isize::MAX.cast_unsigned();
    let dropped = string(text).and_then(|text| {
        Insertion {
            text,
            during_key_press: KEY_PRESSES.get() > 0,
            ends_composition,
            replaces_text: replacement.location != not_found && replacement.length > 0,
        }
        .dropped_text()
    });
    let window = WINDOWS.with_borrow(|windows| windows.get(&address(view)).copied());
    if let (Some(text), Some(window)) = (dropped, window) {
        let event = InputEvent::Ime(ImeEvent::Commit(text));
        INSERTED.with_borrow_mut(|inserted| inserted.push((window, event)));
        if let Some(wake) = WAKE.with_borrow(Clone::clone) {
            wake();
        }
    }
}

/// `insertText:` brings an `NSString` or an `NSAttributedString`.
fn string(text: &AnyObject) -> Option<String> {
    if let Some(text) = text.downcast_ref::<NSString>() {
        return Some(text.to_string());
    }
    let text = text.downcast_ref::<NSAttributedString>()?;
    Some(text.string().to_string())
}
