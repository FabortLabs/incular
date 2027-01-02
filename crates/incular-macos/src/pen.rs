//! An in-application AppKit monitor, not a global event tap. Only
//! confirmed pen/eraser events for registered Incular views are consumed;
//! Apple's mouse-subtype and standalone tablet point events use one path.
use block2::RcBlock;
use incular_core::{
    NormalizedPressure, PointerContactMetadata, PointerDeviceKind, PointerSampleMetadata,
    StylusMetadata,
};
use incular_desktop::{NativePenChange, NativePenEvent, NativePenSink};
use incular_platform::{CapabilitySupport, NativePointerSample};
use objc2::{MainThreadMarker, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventButtonMask, NSEventMask, NSEventSubtype, NSEventType,
    NSPointingDeviceType, NSView,
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ptr::NonNull,
    rc::Rc,
};
use winit::{
    dpi::PhysicalPosition,
    window::{Window, WindowId},
};

const MAX_TOOLS: usize = 32;

struct RegisteredWindow {
    id: WindowId,
    view: Retained<NSView>,
    samples: HashMap<u64, NativePenEvent>,
    blocked: HashSet<u64>,
    // Only mouse-subtype tablet points move the system cursor; native
    // standalone points can be emitted by a second concurrent device.
    cursor_tool: Option<u64>,
}

#[derive(Default)]
struct State {
    sink: Option<NativePenSink>,
    windows: HashMap<isize, RegisteredWindow>,
    tools: HashMap<u64, PointerDeviceKind>,
    monitor: Option<Retained<AnyObject>>,
}

fn remove_monitor(monitor: &AnyObject) {
    // SAFETY: this is the token returned by addLocalMonitor below, removed
    // exactly once on the AppKit thread.
    unsafe { NSEvent::removeMonitor(monitor) };
}

impl Drop for State {
    fn drop(&mut self) {
        if let Some(monitor) = self.monitor.take() {
            remove_monitor(&monitor);
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Pens(Rc<RefCell<State>>);

impl Pens {
    pub(crate) fn start(&self, sink: NativePenSink) {
        self.0.borrow_mut().sink = Some(sink);
    }

    pub(crate) fn support(&self) -> CapabilitySupport {
        if MainThreadMarker::new().is_none() {
            CapabilitySupport::Unsupported
        } else if self.0.borrow().monitor.is_some() {
            CapabilitySupport::Supported
        } else {
            // Installation is attempted only for actual owned windows.
            CapabilitySupport::Unknown
        }
    }

    pub(crate) fn register(&self, window: &Window) -> CapabilitySupport {
        let Some(view) = super::content_view(window) else {
            return CapabilitySupport::Unsupported;
        };
        let Some(native) = view.window() else {
            return CapabilitySupport::Unsupported;
        };
        if MainThreadMarker::new().is_none() || self.0.borrow().sink.is_none() {
            return CapabilitySupport::Unsupported;
        }
        let key = native.windowNumber();
        let id = window.id();
        self.0.borrow_mut().windows.insert(
            key,
            RegisteredWindow {
                id,
                view,
                samples: HashMap::new(),
                blocked: HashSet::new(),
                cursor_tool: None,
            },
        );
        if self.0.borrow().monitor.is_none() {
            let weak = Rc::downgrade(&self.0);
            let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
                let Some(state) = weak.upgrade() else {
                    return event.as_ptr();
                };
                // SAFETY: the local monitor borrows a live event for this
                // invocation; the unchanged original is valid to return.
                let original = unsafe { event.as_ref() };
                let Some(main) = MainThreadMarker::new() else {
                    return event.as_ptr();
                };
                // Never reenter AppKit or the event loop while holding a
                // mutable state borrow (e.g. focus on a confirmed pen down).
                let (consumed, focus, deliveries, sink) = {
                    let Ok(mut state) = state.try_borrow_mut() else {
                        return event.as_ptr();
                    };
                    let (consumed, focus, deliveries) = state.handle(original, main);
                    (consumed, focus, deliveries, state.sink.clone())
                };
                if let Some(window) = focus
                    && window.canBecomeKeyWindow()
                    && !window.isKeyWindow()
                {
                    window.makeKeyWindow();
                }
                if let Some(sink) = sink {
                    for (window, sample) in deliveries {
                        sink(window, sample);
                    }
                }
                if consumed {
                    std::ptr::null_mut()
                } else {
                    event.as_ptr()
                }
            });
            let mask = NSEventMask::TabletPoint
                | NSEventMask::TabletProximity
                | NSEventMask::LeftMouseDown
                | NSEventMask::LeftMouseUp
                | NSEventMask::LeftMouseDragged
                | NSEventMask::RightMouseDown
                | NSEventMask::RightMouseUp
                | NSEventMask::RightMouseDragged
                | NSEventMask::OtherMouseDown
                | NSEventMask::OtherMouseUp
                | NSEventMask::OtherMouseDragged
                | NSEventMask::MouseMoved
                | NSEventMask::MouseExited;
            // SAFETY: the block returns either this invocation's live event
            // or null to consume. AppKit invokes local monitors on the
            // application main thread. No global monitor or input permission.
            let monitor =
                unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) };
            if let Some(monitor) = monitor {
                self.0.borrow_mut().monitor = Some(monitor);
            } else {
                self.0.borrow_mut().windows.remove(&key);
                return CapabilitySupport::Unsupported;
            }
        }
        CapabilitySupport::Supported
    }

    pub(crate) fn reset(&self, window: WindowId) {
        let mut state = self.0.borrow_mut();
        if let Some(window) = state.windows.values_mut().find(|w| w.id == window) {
            window.blocked.extend(
                window
                    .samples
                    .iter()
                    .filter(|(_, event)| event.sample.in_contact == Some(true))
                    .map(|(id, _)| *id),
            );
            window.samples.clear();
            window.cursor_tool = None;
        }
    }

    pub(crate) fn unregister(&self, window: WindowId) {
        let monitor = {
            let mut state = self.0.borrow_mut();
            state.windows.retain(|_, entry| entry.id != window);
            if state.windows.is_empty() {
                state.tools.clear();
                state.monitor.take()
            } else {
                None
            }
        };
        if let Some(monitor) = monitor {
            remove_monitor(&monitor);
        }
    }
}

type Delivery = (WindowId, NativePenEvent);
type Handling = (
    bool,
    Option<Retained<objc2_app_kit::NSWindow>>,
    Vec<Delivery>,
);

impl State {
    fn handle(&mut self, event: &NSEvent, main: MainThreadMarker) -> Handling {
        let ty = event.r#type();
        let key = event.windowNumber();
        if ty == NSEventType::MouseExited {
            // MouseExited is not a tablet-point event. Only end hover if
            // the cursor was last moved by a confirmed mouse-subtype pen.
            let mut result = Vec::new();
            if let Some(window) = self.windows.get_mut(&key)
                && let Some(id) = window.cursor_tool.take()
                && let Some(last) = window.samples.get(&id)
                && last.sample.in_contact == Some(false)
            {
                let mut last = window.samples.remove(&id).unwrap();
                last.change = NativePenChange::Leave;
                result.push((window.id, last));
            }
            return (false, None, result);
        }
        let is_native_proximity = ty == NSEventType::TabletProximity;
        let is_native_point = ty == NSEventType::TabletPoint;
        let owned = self.windows.contains_key(&key);
        if !owned && !is_native_proximity {
            return (false, None, vec![]);
        }
        // The monitor mask contains only the documented mouse types and
        // tablet types; subtype is consulted only for the mouse cases.
        let subtype = (!is_native_point && !is_native_proximity).then(|| event.subtype());
        if is_native_proximity || subtype == Some(NSEventSubtype::TabletProximity) {
            // Standalone proximity may lack a window. Accept only while
            // the foreground/key window is an owned Incular view, or for
            // a tool we already tracked there; never record global data.
            let foreground = owned
                || NSApplication::sharedApplication(main)
                    .keyWindow()
                    .is_some_and(|w| self.windows.contains_key(&w.windowNumber()));
            let token = event.deviceID() as u64;
            if !foreground && !self.tools.contains_key(&token) {
                return (false, None, vec![]);
            }
            let kind = match event.pointingDeviceType() {
                NSPointingDeviceType::Pen => PointerDeviceKind::Stylus,
                NSPointingDeviceType::Eraser => PointerDeviceKind::InvertedStylus,
                _ => return (false, None, vec![]),
            };
            if event.isEnteringProximity() {
                if self.tools.len() < MAX_TOOLS || self.tools.contains_key(&token) {
                    self.tools.insert(token, kind);
                }
                return (owned, None, vec![]);
            }
            self.tools.remove(&token);
            let mut result = Vec::new();
            for window in self.windows.values_mut() {
                window.blocked.remove(&token);
                if window.cursor_tool == Some(token) {
                    window.cursor_tool = None;
                }
                if let Some(mut sample) = window.samples.remove(&token) {
                    sample.change = NativePenChange::Leave;
                    result.push((window.id, sample));
                }
            }
            return (owned, None, result);
        }
        if !is_native_point && subtype != Some(NSEventSubtype::TabletPoint) {
            if let Some(window) = self.windows.get_mut(&key) {
                window.cursor_tool = None;
            }
            return (false, None, vec![]);
        }
        let token = event.deviceID() as u64;
        let Some(kind) = self.tools.get(&token).copied() else {
            // A tablet puck or an unknown tool (e.g. was in proximity
            // before the app started) isn't evidence of a stylus.
            return (false, None, vec![]);
        };
        let Some(window) = self.windows.get_mut(&key) else {
            return (false, None, vec![]);
        };
        let Some(native) = window.view.window() else {
            return (false, None, vec![]);
        };
        let local = window
            .view
            .convertPoint_fromView(event.locationInWindow(), None);
        let bounds = window.view.bounds();
        let x = local.x - bounds.origin.x;
        let y = if window.view.isFlipped() {
            local.y - bounds.origin.y
        } else {
            bounds.size.height - (local.y - bounds.origin.y)
        };
        let scale = native.backingScaleFactor();
        let position = PhysicalPosition::new(x * scale, y * scale);
        // NSView.hitTest accepts a point in its superview coordinates.
        // A native child view above our drawn surface must keep its events.
        // SAFETY: the registered Winit view is live and the local monitor
        // runs on its owning main thread.
        let superview = unsafe { window.view.superview() };
        let parent_point = superview
            .as_ref()
            .map_or(event.locationInWindow(), |parent| {
                parent.convertPoint_fromView(event.locationInWindow(), None)
            });
        let owns_hit = window
            .view
            .hitTest(parent_point)
            .is_some_and(|hit| Retained::as_ptr(&hit) == Retained::as_ptr(&window.view));
        let inside = owns_hit
            && x >= 0.
            && y >= 0.
            && x < bounds.size.width
            && y < bounds.size.height
            && scale.is_finite()
            && scale > 0.;
        let mask = event.buttonMask();
        let contact = mask.contains(NSEventButtonMask::PenTip);
        if !contact || ty == NSEventType::LeftMouseDown {
            window.blocked.remove(&token);
        } else if window.blocked.contains(&token) {
            return (true, None, vec![]);
        }
        if !inside
            && window
                .samples
                .get(&token)
                .is_none_or(|old| old.sample.in_contact != Some(true))
        {
            if let Some(mut old) = window.samples.remove(&token) {
                old.change = NativePenChange::Leave;
                return (false, None, vec![(window.id, old)]);
            }
            // Do not consume native title-bar, other NSView, or outside
            // input that Incular does not own.
            return (false, None, vec![]);
        }
        let pressure = NormalizedPressure::new(f64::from(event.pressure()));
        let previous = window.samples.get(&token);
        let started = contact
            && previous.is_none_or(|old| old.sample.in_contact != Some(true))
            && (ty == NSEventType::LeftMouseDown || previous.is_some());
        // A held pen entering the view, or moving after a focus reset,
        // must not become a fresh stroke merely because it has pressure.
        if contact && !started && previous.is_none() {
            return (true, None, vec![]);
        }
        let sample = NativePenEvent {
            token,
            position,
            change: if started {
                NativePenChange::Begin
            } else {
                NativePenChange::Sample
            },
            sample: NativePointerSample {
                device: None,
                kind,
                in_contact: Some(contact),
                sample: PointerSampleMetadata {
                    pressure,
                    // AppKit reports scaled, unitless tilt axes -1..1.
                    // Without a calibrated degree mapping the portable
                    // angular orientation is unavailable, not guessed.
                    stylus: Some(StylusMetadata {
                        orientation: None,
                        barrel_button: mask.intersects(
                            NSEventButtonMask::PenLowerSide | NSEventButtonMask::PenUpperSide,
                        ),
                    }),
                    contact: PointerContactMetadata {
                        raw_pressure: pressure.map(NormalizedPressure::get),
                        pressure_min: 0.,
                        pressure_max: 1.,
                        ..PointerContactMetadata::DEFAULT
                    },
                },
            },
        };
        if !window.samples.contains_key(&token) && window.samples.len() >= MAX_TOOLS {
            return (true, None, vec![]);
        }
        if !is_native_point {
            window.cursor_tool = Some(token);
        }
        window.samples.insert(token, sample);
        (true, started.then_some(native), vec![(window.id, sample)])
    }
}
