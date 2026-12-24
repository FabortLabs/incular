//! Between Android's `AccessibilityNodeProvider`, which Kotlin implements,
//! and [`AccessibilityBridge`]. Sending an event makes Android ask for nodes
//! at once, so events leave only after the engine borrow ended.

use super::{AndroidShell, SHELL, java, schedule_frame_if_needed, with_shell};
use crate::accessibility::{AccessibilityBridge, ActionArguments, VirtualEvent, encode_events};
use jni_sys::{JNIEnv, jboolean, jbyteArray, jclass, jfloat, jint, jstring};

/// Brings the virtual views up to date with the last frame.
pub(super) fn take_events(shell: &mut AndroidShell) -> Vec<VirtualEvent> {
    let bridge = &mut shell.accessibility;
    if let Some(locale) = shell.engine.take_application_locale_update() {
        bridge.set_locale(locale.to_string());
    }
    for (node, event) in shell.engine.take_semantics_events() {
        shell
            .accessibility_events
            .extend(bridge.report(node, event));
    }
    let update = bridge
        .projection()
        .and_then(|projection| shell.engine.sync_semantics(projection));
    if let Some(update) = update {
        shell.accessibility_events.extend(bridge.apply(update));
    }
    std::mem::take(&mut shell.accessibility_events)
}

pub(super) fn send(events: &[VirtualEvent]) {
    if !events.is_empty() {
        java::call_void(
            c"sendAccessibilityEvents",
            c"([B)V",
            &[java::Arg::Bytes(&encode_events(events))],
        );
    }
}

/// Follows `AccessibilityManager`: whether anything listens, and whether a
/// finger explores the screen instead of pressing it.
pub(super) extern "system" fn native_state(
    _env: *mut JNIEnv,
    _class: jclass,
    enabled: jboolean,
    explores_touch: jboolean,
) {
    with_shell(|shell| {
        shell.accessibility.set_enabled(enabled != 0);
        if explores_touch == 0 {
            let events = shell.accessibility.stop_reading();
            shell.accessibility_events.extend(events);
        }
        shell.engine.set_semantics_enabled(enabled != 0);
        shell.publish_environment();
    });
}

/// Describes a view, or returns null when there is none.
pub(super) extern "system" fn native_node(
    env: *mut JNIEnv,
    _class: jclass,
    id: jint,
) -> jbyteArray {
    let (node, starts_reading) = SHELL.with(|shell| {
        shell.borrow_mut().as_mut().map_or((None, false), |shell| {
            let was_in_use = shell.accessibility.is_in_use();
            let node = shell.accessibility.describe(id);
            let starts_reading = !was_in_use && shell.accessibility.is_in_use();
            if starts_reading {
                shell.publish_environment();
            }
            (node, starts_reading)
        })
    });
    // Android may ask from inside an event, so what the frame reports waits
    // for that frame.
    if starts_reading {
        schedule_frame_if_needed();
    }
    node.map_or(std::ptr::null_mut(), |node| {
        // SAFETY: JNI passes this thread's environment.
        unsafe { java::new_bytes(env, &node.encode()) }
    })
}

/// The view with the input focus or the reader's focus, or -1.
pub(super) extern "system" fn native_focus(
    _env: *mut JNIEnv,
    _class: jclass,
    input: jboolean,
) -> jint {
    SHELL
        .with(|shell| {
            shell
                .borrow()
                .as_ref()?
                .accessibility
                .find_focus(input != 0)
        })
        .unwrap_or(-1)
}

/// `selection_start` and `selection_end` are -1 when the action came without
/// a selection.
#[allow(
    clippy::too_many_arguments,
    reason = "mirrors the JNI signature of IncularNative.nativeAccessibilityAction"
)]
pub(super) extern "system" fn native_action(
    env: *mut JNIEnv,
    _class: jclass,
    id: jint,
    action: jint,
    selection_start: jint,
    selection_end: jint,
    granularity: jint,
    extend_selection: jboolean,
    text: jstring,
) -> jboolean {
    let arguments = ActionArguments {
        selection: (selection_start >= 0 && selection_end >= 0)
            .then_some([selection_start, selection_end]),
        granularity,
        extend_selection: extend_selection != 0,
        // SAFETY: JNI passes this thread's environment and null or a String.
        text: unsafe { java::string_from_java(env, text) },
    };
    let mut handled = false;
    with_shell(|shell| {
        let performed = shell.accessibility.perform(id, action, &arguments);
        handled = performed.handled;
        shell.accessibility_events.extend(performed.events);
        if let Some(request) = performed.request {
            shell.engine.perform_semantic_action(request);
        }
    });
    jboolean::from(handled)
}

/// The exploring finger moved to `x`, `y`, or left the screen.
pub(super) extern "system" fn native_hover(
    _env: *mut JNIEnv,
    _class: jclass,
    x: jfloat,
    y: jfloat,
    left: jboolean,
) {
    with_shell(|shell| {
        let node = (left == 0)
            .then(|| {
                shell
                    .engine
                    .semantic_node_at(x.into(), y.into(), AccessibilityBridge::is_explored)
            })
            .flatten();
        let events = shell.accessibility.hover(node);
        shell.accessibility_events.extend(events);
    });
}
