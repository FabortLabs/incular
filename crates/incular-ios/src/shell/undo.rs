//! The system's undo: the three-finger swipes, shaking the phone and an
//! iPad keyboard's buttons, after Flutter's `FlutterUndoManagerPlugin`.
//!
//! `NSUndoManager` offers what is registered with it, so one stand-in action
//! each is registered for undo and redo, and running it asks the app.

use super::{IncularTarget, TARGET, controller, defer, text_input};
use block2::RcBlock;
use incular_platform::{PlatformEvent, UndoDirection, UndoManagerCommand};
use objc2::{msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::NSUndoManager;
use std::ptr::NonNull;

/// The undo manager of what has the keyboard, else of the window.
fn manager() -> Option<Retained<NSUndoManager>> {
    match text_input::active_view() {
        Some(view) => view.undoManager(),
        None => controller()?.undoManager(),
    }
}

pub(super) fn apply(command: &UndoManagerCommand) {
    let UndoManagerCommand::SetUndoState { can_undo, can_redo } = *command;
    let (Some(manager), Some(target)) = (manager(), TARGET.get()) else {
        return;
    };
    let groups_by_event = manager.groupsByEvent();
    manager.setGroupsByEvent(false);
    // SAFETY: the target is never released.
    unsafe { manager.removeAllActionsWithTarget(target) };
    if can_undo {
        register(&manager, target, UndoDirection::Undo, true);
    }
    if can_redo {
        // Undoing an action is what makes one available to redo.
        register(&manager, target, UndoDirection::Undo, false);
        manager.undo();
    }
    if let Some(view) = text_input::active_view() {
        // An iPad's keyboard looks at the undo state again only when its bar
        // changes.
        let bar = view.inputAssistantItem();
        bar.setLeadingBarButtonGroups(&bar.leadingBarButtonGroups());
    }
    manager.setGroupsByEvent(groups_by_event);
}

/// Registers a stand-in that registers its opposite when it runs, and asks
/// the app when `asks`.
fn register(
    manager: &NSUndoManager,
    target: &'static IncularTarget,
    direction: UndoDirection,
    asks: bool,
) {
    let handler = RcBlock::new(move |_target: NonNull<AnyObject>| {
        if let Some(manager) = self::manager() {
            let opposite = match direction {
                UndoDirection::Undo => UndoDirection::Redo,
                UndoDirection::Redo => UndoDirection::Undo,
            };
            register(&manager, target, opposite, true);
        }
        if asks {
            // The app answers at once with its new undo state, which may
            // register nothing until the manager is done with this one.
            defer(|shell| {
                shell.engine.platform_event(PlatformEvent::Undo(direction));
            });
        }
    });
    manager.beginUndoGrouping();
    // SAFETY: the handler takes the target, which is never released.
    unsafe {
        let _: () = msg_send![manager, registerUndoWithTarget: target, handler: &*handler];
    }
    manager.endUndoGrouping();
}
