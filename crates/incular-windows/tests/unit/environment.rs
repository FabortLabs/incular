//! Display, preference, activation and power changes reach the state through a
//! window Windows sends them to. The messages here go to that window alone.

use super::*;
use std::sync::atomic::AtomicUsize;
use windows_sys::Win32::{
    Foundation::HWND,
    System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::{
        FindWindowExW, GetWindowThreadProcessId, IsWindow, IsWindowVisible,
        PBT_APMPOWERSTATUSCHANGE, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
        SendMessageW, WM_ACTIVATEAPP, WM_DEVICECHANGE, WM_DISPLAYCHANGE, WM_NULL,
        WM_POWERBROADCAST, WM_SETTINGCHANGE,
    },
};

/// This thread's listener among the top-level windows. Searching from the
/// desktop never finds a message-only window, which gets no broadcasts.
fn listener() -> Option<HWND> {
    let class: Vec<u16> = "IncularSystemListener\0".encode_utf16().collect();
    let mut window = 0;
    loop {
        // SAFETY: `class` is a terminated string that outlives the call.
        window = unsafe { FindWindowExW(0, window, class.as_ptr(), std::ptr::null()) };
        if window == 0 {
            return None;
        }
        // SAFETY: the process id is optional; neither call keeps a pointer.
        if unsafe { GetWindowThreadProcessId(window, std::ptr::null_mut()) == GetCurrentThreadId() }
        {
            return Some(window);
        }
    }
}

fn send(window: HWND, message: u32) {
    send_with(window, message, 0);
}

fn send_with(window: HWND, message: u32, detail: u32) {
    // SAFETY: none of the messages sent here carries a pointer.
    unsafe { SendMessageW(window, message, detail as usize, 0) };
}

#[test]
fn display_and_preference_changes_are_heard_without_polling() {
    let state = WindowsEnvironmentState::default();
    assert!(state.take_display_change());
    assert!(state.take_display_change(), "without a listener, poll");

    let wakes = Arc::new(AtomicUsize::new(0));
    let counted = wakes.clone();
    state.start_watch(Arc::new(move || {
        counted.fetch_add(1, Ordering::Relaxed);
    }));
    let window = listener().expect("a top-level listener window");
    // SAFETY: asks about a window this thread owns.
    assert_eq!(unsafe { IsWindowVisible(window) }, 0);
    let _ = (state.take_display_change(), state.take_settings_change());
    wakes.store(0, Ordering::Relaxed);

    // message, displays changed, preferences changed, wakes
    for (message, displays, settings, woken) in [
        (WM_NULL, false, false, 0),
        (WM_DISPLAYCHANGE, true, false, 1),
        (WM_SETTINGCHANGE, true, true, 1),
        (WM_DEVICECHANGE, true, true, 1),
    ] {
        send(window, message);
        assert_eq!(state.take_display_change(), displays, "{message:#x}");
        assert_eq!(state.take_settings_change(), settings, "{message:#x}");
        assert_eq!(wakes.swap(0, Ordering::Relaxed), woken, "{message:#x}");
        assert!(!state.take_display_change(), "a change is reported once");
        assert!(!state.take_settings_change(), "a change is reported once");
    }

    drop(state);
    // SAFETY: accepts any value, including a destroyed window's.
    assert_eq!(unsafe { IsWindow(window) }, 0);
}

#[test]
fn activation_and_sleep_are_reported_once_and_in_order() {
    use PlatformLifecycle::{Active, Inactive, Resumed, Suspended};

    let state = WindowsEnvironmentState::default();
    let wakes = Arc::new(AtomicUsize::new(0));
    let counted = wakes.clone();
    state.start_watch(Arc::new(move || {
        counted.fetch_add(1, Ordering::Relaxed);
    }));
    let window = listener().expect("a top-level listener window");
    // Whatever has the foreground while the tests run, start from here.
    send_with(window, WM_ACTIVATEAPP, 0);
    let _ = state.take_lifecycle_events();
    wakes.store(0, Ordering::Relaxed);

    let activate = |active: bool| (WM_ACTIVATEAPP, u32::from(active));
    let power = |event: u32| (WM_POWERBROADCAST, event);
    for (step, ((message, detail), expected)) in [
        (activate(true), Some(Active)),
        (activate(true), None),
        (power(PBT_APMPOWERSTATUSCHANGE), None),
        (power(PBT_APMSUSPEND), Some(Suspended)),
        (power(PBT_APMSUSPEND), None),
        (power(PBT_APMRESUMEAUTOMATIC), Some(Resumed)),
        (power(PBT_APMRESUMESUSPEND), None),
        // The lock screen takes over as the computer goes to sleep, and is
        // still there when it wakes.
        (power(PBT_APMSUSPEND), Some(Suspended)),
        (activate(false), None),
        (power(PBT_APMRESUMEAUTOMATIC), Some(Inactive)),
        (activate(true), Some(Active)),
        // Use of the application ends a sleep Windows never said was over.
        (power(PBT_APMSUSPEND), Some(Suspended)),
        (activate(true), Some(Resumed)),
        (activate(false), Some(Inactive)),
    ]
    .into_iter()
    .enumerate()
    {
        send_with(window, message, detail);
        assert_eq!(
            state.take_lifecycle_events(),
            Vec::from_iter(expected),
            "step {step}"
        );
    }
    assert!(!state.application_active());
    assert!(wakes.load(Ordering::Relaxed) > 0, "the event loop wakes");
    assert!(!state.take_settings_change());
}
