//! The on-screen keyboard, after Flutter's `FlutterTextInputPlugin`.
//!
//! The runtime's [`TextInputCommand`]s attach a hidden [`InputView`] to a
//! field and give it the keyboard. The view edits its own copy of the text
//! and reports each edit.

mod edit_menu;
mod scribble;
mod traits;
mod view;

use super::Effect;
use incular_platform::{
    SystemContextMenuRequest, TextInputClientId, TextInputCommand, TextInputConfiguration,
    TextInputGeometry, TextInputState,
};
use objc2::{available, msg_send, rc::Retained, runtime::AnyObject, sel};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize};
use objc2_ui_kit::{NSObjectUIAccessibility, UIView};
use std::cell::RefCell;

pub(super) use view::InputView;

/// Removing a view at once makes the keyboard flicker while the next field
/// takes over.
const REMOVAL_DELAY: f64 = 0.1;

struct TextInput {
    /// Holds the input views, hidden from the screen and from VoiceOver.
    hider: Retained<UIView>,
    active: Option<Retained<InputView>>,
    /// The fields of forms with a password, which iOS may still fill or
    /// save, until the app finishes the form.
    autofill: Vec<Retained<InputView>>,
    pencil: Option<Retained<scribble::ScribbleDelegate>>,
}

thread_local! {
    static TEXT_INPUT: RefCell<Option<TextInput>> = const { RefCell::new(None) };
}

fn with_input<R>(f: impl FnOnce(&mut TextInput) -> R) -> Option<R> {
    let mtm = MainThreadMarker::new()?;
    TEXT_INPUT.with(|input| {
        let mut input = input.try_borrow_mut().ok()?;
        Some(f(input.get_or_insert_with(|| {
            let hider = UIView::new(mtm);
            hider.setClipsToBounds(true);
            hider.setAccessibilityElementsHidden(true, mtm);
            TextInput {
                hider,
                active: None,
                autofill: Vec::new(),
                pencil: None,
            }
        })))
    })
}

/// Lets a pencil write in the fields the app shows in `view`.
pub(super) fn accept_pencil(view: &UIView, mtm: MainThreadMarker) {
    let delegate = scribble::ScribbleDelegate::install(view, mtm);
    let _ = with_input(|input| input.pencil = Some(delegate));
}

/// Moves the input view along with its field after a frame.
pub(super) fn follow_field(geometry: &TextInputGeometry) {
    let Some(view) = active_for(geometry.client) else {
        return;
    };
    if let Some(size) = view.follow(geometry) {
        let origin = ns_rect(incular_core::Rect::from_origin_size(
            geometry.origin,
            incular_core::Size::ZERO,
        ))
        .origin;
        let _ = with_input(|input| {
            let frame = NSRect::new(origin, size);
            if input.hider.frame() != frame {
                input.hider.setFrame(frame);
            }
        });
    }
}

/// The app's view, which the caret's place is relative to.
fn host_view() -> Option<Retained<UIView>> {
    super::view().map(Retained::into_super)
}

/// The view that has the keyboard, or takes it next.
pub(super) fn active_view() -> Option<Retained<InputView>> {
    with_input(|input| input.active.clone()).flatten()
}

/// The caret or composing text of the active field, in the app's view.
pub(super) fn caret() -> Option<NSRect> {
    active_view()?.caret()
}

fn active_for(client: TextInputClientId) -> Option<Retained<InputView>> {
    active_view().filter(|view| view.client() == Some(client))
}

pub(super) fn apply(command: TextInputCommand) {
    match command {
        TextInputCommand::SetClient {
            configuration,
            state,
            caret_rect,
        } => {
            if configuration.enabled && !configuration.read_only {
                let client = configuration.client;
                attach(configuration, &state);
                set_caret(client, caret_rect);
            } else {
                // A read-only field opens no input connection.
                detach();
            }
        }
        TextInputCommand::Update { client, state } => {
            if let Some(view) = active_for(client) {
                view.set_state(&state);
            }
        }
        TextInputCommand::SetCaretRect { client, rect } => set_caret(client, rect),
        TextInputCommand::Show { client } => {
            if let Some(view) = active_for(client) {
                install(&view);
                view.take_keyboard();
            }
        }
        TextInputCommand::Hide { client } => {
            if let Some(view) = active_for(client) {
                view.release_keyboard();
            }
        }
        TextInputCommand::Clear { client } => {
            if active_for(client).is_some() {
                detach();
            }
        }
        TextInputCommand::FinishAutofillContext { action } => {
            finish_autofill(action.should_save());
        }
    }
}

fn set_caret(client: TextInputClientId, rect: incular_core::Rect) {
    if let Some(view) = active_for(client) {
        view.set_caret(ns_rect(rect));
    }
}

fn attach(configuration: TextInputConfiguration, state: &TextInputState) {
    if let Some(view) = active_for(configuration.client) {
        view.reconfigure(configuration);
        view.set_state(state);
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let view = join_form(mtm, configuration);
    view.set_state(state);
    install(&view);
    let previous = with_input(|input| input.active.replace(view.clone())).flatten();
    view.reloadInputViews();
    if let Some(previous) = previous.filter(|previous| !is_same(previous, &view)) {
        previous.retire();
        // The next field takes the keyboard over before the view goes.
        if !is_retained_for_autofill(&previous) {
            previous.forget_text();
            remove_later(&previous);
        }
    }
}

/// The view of the field that takes the keyboard. iOS fills and saves a form
/// with a password as a whole, so its other fields get views as well.
fn join_form(mtm: MainThreadMarker, configuration: TextInputConfiguration) -> Retained<InputView> {
    let fields = super::run_engine(|shell| shell.engine.autofill_fields()).unwrap_or_default();
    let has_password = fields
        .iter()
        .any(|field| traits::is_password(field.obscure_text, &field.traits));
    let is_form = has_password && fields.iter().any(|field| field.grouped);
    let kept = with_input(|input| input.autofill.clone()).unwrap_or_default();
    for view in &kept {
        view.hide_from_autofill();
    }

    let mut focused = None;
    for field in fields {
        let is_focused = field.client == Some(configuration.client);
        if !is_focused && !is_form {
            continue;
        }
        let known = kept
            .iter()
            .find(|view| view.autofill_id() == Some(field.id));
        let view = known.cloned().unwrap_or_else(|| {
            let view = InputView::for_autofill(mtm, &field);
            if is_form {
                let _ = with_input(|input| input.autofill.push(view.clone()));
            }
            view
        });
        if is_focused {
            view.connect(configuration.clone(), has_password);
            focused = Some(view);
        } else {
            view.show_field(field, has_password);
            install(&view);
        }
    }
    focused.unwrap_or_else(|| InputView::new(mtm, configuration))
}

/// Puts `view` where UIKit can give it the keyboard.
fn install(view: &InputView) {
    let (Some(host), Some(hider)) = (host_view(), with_input(|input| input.hider.clone())) else {
        return;
    };
    if !view.isDescendantOfView(&hider) {
        hider.addSubview(view);
    }
    if hider.superview().is_none_or(|parent| parent != host) {
        host.addSubview(&hider);
    }
}

/// Lets the active field go. A field that takes over in the same turn has
/// the keyboard by the time [`release_abandoned`] looks.
fn detach() {
    if let Some(view) = active_view() {
        view.retire();
        super::push_effect(Effect::ReleaseKeyboard);
    }
}

/// Hides the keyboard when no field followed the one that was let go.
pub(super) fn release_abandoned() {
    let Some(view) = active_view().filter(|view| view.client().is_none()) else {
        return;
    };
    view.release_keyboard();
    let _ = with_input(|input| input.active = None);
    if !is_retained_for_autofill(&view) {
        view.forget_text();
        view.removeFromSuperview();
    }
}

/// Gives up the keyboard of a field whose focus the runtime did not take back.
fn release_later(client: TextInputClientId) {
    super::push_effect(Effect::TextInput(TextInputCommand::Hide { client }));
}

fn is_same(first: &InputView, second: &InputView) -> bool {
    std::ptr::eq(first, second)
}

fn is_retained_for_autofill(view: &Retained<InputView>) -> bool {
    with_input(|input| input.autofill.iter().any(|kept| is_same(kept, view))).unwrap_or(false)
}

/// Ends the form. iOS offers to save a form's fields when they leave the
/// screen with their text.
fn finish_autofill(save: bool) {
    let Some(views) = with_input(|input| std::mem::take(&mut input.autofill)) else {
        return;
    };
    if save {
        for view in &views {
            view.show_to_autofill();
        }
    }
    let active = active_view();
    for view in views {
        if active.as_ref().is_some_and(|active| is_same(active, &view)) && view.client().is_some() {
            // Still in use: it starts the next form.
            let _ = with_input(|input| input.autofill.push(view));
            continue;
        }
        if !save {
            view.forget_text();
        }
        view.removeFromSuperview();
    }
}

fn remove_later(view: &InputView) {
    // SAFETY: `removeFromSuperview` takes no argument, and the run loop
    // retains the view until then.
    unsafe {
        let _: () = msg_send![
            view,
            performSelector: sel!(removeFromSuperview),
            withObject: std::ptr::null::<AnyObject>(),
            afterDelay: REMOVAL_DELAY
        ];
    }
}

/// Shows or hides the system's text menu, which takes its commands from the
/// field that has the keyboard.
pub(super) fn show_menu(request: SystemContextMenuRequest) {
    if !available!(ios = 16.0) {
        return;
    }
    match request {
        SystemContextMenuRequest::Show { target, items } => {
            let Some((view, host)) = active_view()
                .filter(|view| view.isFirstResponder())
                .zip(host_view())
            else {
                incular_core::FlutterError::report_unhandled(
                    "iOS host",
                    "the system's text menu needs a field with the keyboard",
                );
                return;
            };
            view.show_menu(host.convertRect_toView(ns_rect(target), Some(&view)), items);
        }
        SystemContextMenuRequest::Hide => {
            if let Some(view) = active_view() {
                view.hide_menu();
            }
        }
    }
}

fn ns_rect(rect: incular_core::Rect) -> NSRect {
    NSRect::new(
        NSPoint::new(f64::from(rect.origin.x), f64::from(rect.origin.y)),
        NSSize::new(f64::from(rect.size.width), f64::from(rect.size.height)),
    )
}

/// Types from the camera into the focused field (Live Text).
pub(super) fn start_live_text() {
    if let Some(view) = active_view().filter(|view| view.isFirstResponder()) {
        // SAFETY: the action takes any sender, or none.
        unsafe { view.captureTextFromCamera(None) };
    }
}
