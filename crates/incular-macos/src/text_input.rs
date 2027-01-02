//! An NSTextInputClient on the window's own Winit view. Winit still owns
//! every view, native event and window. Only editable, non-password clients
//! opt into document-aware text input.

use crate::text_input_state as state;
use incular_platform::{PlatformEvent, TextInputClientId, TextInputCommand, TextInputState};
use objc2::runtime::{AnyClass, AnyObject, ClassBuilder};
use objc2_app_kit::NSView;
use std::{cell::RefCell, collections::HashMap, sync::Arc};
use winit::window::{Window, WindowId};

mod client;

type Wake = Arc<dyn Fn() + Send + Sync>;
struct KeyPress {
    text: Option<String>,
    output: state::KeyOutput,
}
struct Attachment {
    editor: WindowId,
    client: TextInputClientId,
    /// Never store password text. None preserves Winit's original path.
    snapshot: Option<TextInputState>,
    shown: bool,
    private_input: bool,
    winit_key_depth: u32,
    keys: Vec<KeyPress>,
}
struct View {
    holder: WindowId,
    original: &'static AnyClass,
    discarding: bool,
    needs_discard: bool,
    attachment: Option<Attachment>,
}
thread_local! {
    static VIEWS: RefCell<HashMap<usize, View>> = RefCell::default();
    static EVENTS: RefCell<Vec<(WindowId, PlatformEvent)>> = const { RefCell::new(Vec::new()) };
    static WAKE: RefCell<Option<Wake>> = const { RefCell::new(None) };
}

pub(crate) fn start_watch(wake: Wake) {
    WAKE.set(Some(wake));
}

pub(crate) fn take_events() -> Vec<(WindowId, PlatformEvent)> {
    EVENTS.take()
}

fn address(view: &AnyObject) -> usize {
    std::ptr::from_ref(view).addr()
}

fn install(view: &NSView, holder: WindowId) -> bool {
    let object: &AnyObject = view;
    let addr = address(object);
    if VIEWS.with_borrow(|views| views.get(&addr).is_some_and(|host| host.holder == holder)) {
        return true;
    }
    let class = object.class();
    // Only the exact Winit content view is supported. Do not modify an
    // arbitrary native or embedded view, or globally replace a class method.
    if class.name() != c"WinitView" {
        return false;
    }
    let subclass = if let Some(existing) = AnyClass::get(c"IncularTextInputView") {
        if existing.superclass() != Some(class) {
            return false;
        }
        existing
    } else {
        let Some(mut builder) = ClassBuilder::new(c"IncularTextInputView", class) else {
            return false;
        };
        client::register(&mut builder);
        builder.register()
    };
    VIEWS.with_borrow_mut(|views| {
        views.insert(
            addr,
            View {
                holder,
                original: class,
                discarding: false,
                needs_discard: false,
                attachment: None,
            },
        )
    });
    // SAFETY: same Winit instance, direct subclass with identical ivar and
    // allocation layout. This runs only on AppKit's main thread.
    unsafe { AnyObject::set_class(object, subclass) };
    true
}

pub(crate) fn window_destroyed(window: &Window) {
    let id = window.id();
    if let Some(view) = crate::content_view(window) {
        let object: &AnyObject = &view;
        if let Some(host) = VIEWS.with_borrow_mut(|views| views.remove(&address(object))) {
            // SAFETY: restores the identical original class of this owned
            // instance before Winit drops it.
            if object.class().name() == c"IncularTextInputView" {
                unsafe { AnyObject::set_class(object, host.original) };
            }
        }
    }
    VIEWS.with_borrow_mut(|views| {
        for view in views.values_mut() {
            if view
                .attachment
                .as_ref()
                .is_some_and(|attachment| attachment.editor == id)
            {
                view.attachment = None;
                view.needs_discard = true;
            }
        }
    });
    EVENTS.with_borrow_mut(|events| events.retain(|(editor, _)| *editor != id));
}

pub(crate) fn needs_client(window: &Window, editor: WindowId) -> bool {
    let raw_window_handle::RawWindowHandle::AppKit(handle) =
        incular_desktop::winit_adapter::raw_window_handles(window).window
    else {
        return false;
    };
    VIEWS.with_borrow(|views| {
        views
            .get(&handle.ns_view.as_ptr().addr())
            .is_none_or(|host| {
                host.holder != window.id()
                    || host
                        .attachment
                        .as_ref()
                        .is_none_or(|attachment| attachment.editor != editor)
            })
    })
}

/// Only a live private connection uses Winit's original IME callbacks.
/// Its setMarkedText emits unscoped preedit even when ime_allowed is false,
/// so Clear, Hide, focus loss and reset must silence late callbacks. Ordinary
/// keyDown still forwards directly to Winit independently of this gate.
fn use_winit(view: &AnyObject) -> bool {
    let active = client::active(view);
    VIEWS.with_borrow(|views| {
        views.get(&address(view)).is_some_and(|host| {
            state::forward_private_ime(
                active,
                host.discarding || host.needs_discard,
                host.attachment
                    .as_ref()
                    .map(|attachment| (attachment.shown, attachment.private_input)),
            )
        })
    })
}

/// Returns true when Winit's IME command is superseded by this bridge.
pub(crate) fn apply(window: &Window, editor: WindowId, command: &TextInputCommand) -> bool {
    let Some(view) = crate::content_view(window) else {
        return false;
    };
    if matches!(command, TextInputCommand::SetClient { .. }) && !install(&view, window.id()) {
        return false;
    }
    let addr = address(&view);
    let Some((handled, reset)) = VIEWS.with_borrow_mut(|views| {
        let host = views.get_mut(&addr)?;
        if host.holder != window.id() {
            return None;
        }
        if let TextInputCommand::SetClient {
            configuration,
            state,
            ..
        } = command
        {
            let snapshot = state::supports_document_input(configuration).then(|| state.clone());
            let handled = snapshot.is_some();
            let reset = host
                .attachment
                .as_ref()
                .filter(|previous| {
                    previous.editor != editor
                        || previous.client != configuration.client
                        || (previous.snapshot.is_some() && !handled)
                        || previous
                            .snapshot
                            .as_ref()
                            .zip(snapshot.as_ref())
                            .is_some_and(|(previous, next)| state::invalidates_mark(previous, next))
                })
                .map(|previous| (previous.editor, previous.client))
                .or_else(|| host.needs_discard.then_some((editor, configuration.client)));
            host.needs_discard = false;
            host.discarding = reset.is_some();
            host.attachment = Some(Attachment {
                editor,
                client: configuration.client,
                snapshot,
                shown: reset.is_none(),
                private_input: configuration.enabled && !configuration.read_only && !handled,
                winit_key_depth: 0,
                keys: Vec::new(),
            });
            return Some((handled, reset));
        }
        let attachment = host.attachment.as_mut()?;
        let client = match command {
            TextInputCommand::Update { client, .. }
            | TextInputCommand::Show { client }
            | TextInputCommand::SetCaretRect { client, .. }
            | TextInputCommand::Hide { client }
            | TextInputCommand::Clear { client } => *client,
            _ => return Some((false, None)),
        };
        // Delayed Clear/Update from a previous popup or editor cannot change
        // the currently installed native attachment.
        if editor != attachment.editor || client != attachment.client {
            return Some((true, None));
        }
        let handled = attachment.snapshot.is_some();
        let invalidated = match command {
            TextInputCommand::Update { state, .. } => attachment
                .snapshot
                .as_ref()
                .is_some_and(|old| state::invalidates_mark(old, state)),
            TextInputCommand::Hide { .. } | TextInputCommand::Clear { .. } => true,
            _ => false,
        };
        match command {
            TextInputCommand::Update { state, .. } if handled => {
                attachment.snapshot = Some(state.clone())
            }
            TextInputCommand::Show { .. } => attachment.shown = true,
            TextInputCommand::Hide { .. } => attachment.shown = false,
            TextInputCommand::Clear { .. } => host.attachment = None,
            _ => {}
        }
        host.discarding = invalidated;
        Some((handled, invalidated.then_some((editor, client))))
    }) else {
        return false;
    };

    // Never invoke AppKit while borrowing the state map; it may reenter its
    // text client. Discard the old marked text after withdrawing its session.
    if let Some((old_editor, old_client)) = reset {
        EVENTS.with_borrow_mut(|events| events.retain(|(target, event)| {
            *target != old_editor || !matches!(event, PlatformEvent::TextInputReplacementForClient { client, .. } | PlatformEvent::TextInputForClient { client, .. } if *client == old_client)
        }));
        if let Some(context) = view.inputContext() {
            context.discardMarkedText();
        }
        VIEWS.with_borrow_mut(|views| {
            if let Some(host) = views.get_mut(&addr) {
                host.discarding = false;
                if matches!(command, TextInputCommand::SetClient { .. })
                    && let Some(attachment) = host.attachment.as_mut()
                {
                    attachment.shown = true;
                }
            }
        });
    }
    if handled {
        // Our keyDown does the one interpretKeyEvents call. The original
        // Winit keyDown remains the only producer of ordinary key packets.
        window.set_ime_allowed(false);
        if let TextInputCommand::SetClient {
            caret_rect: rect, ..
        }
        | TextInputCommand::SetCaretRect { rect, .. } = command
        {
            window.set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(
                    f64::from(rect.origin.x),
                    f64::from(rect.origin.y),
                ),
                winit::dpi::LogicalSize::new(
                    f64::from(rect.size.width.max(1.0)),
                    f64::from(rect.size.height.max(1.0)),
                ),
            );
        }
    }
    handled
}
