use crate::{Backend, DeviceError, Event, Frame, MAX_PADS, Pad, PadId, Samples, system};
use incular_animation::scheduler::Ticker;
use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails};
use incular_platform::device::{
    post_to_ui_thread,
    visibility::{self, VisibilityObserver},
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

type Callback = Box<dyn FnMut(Result<&Frame, &DeviceError>)>;
type Factory = Box<dyn FnMut() -> Result<Box<dyn Backend>, DeviceError>>;
struct Listener {
    callback: RefCell<Callback>,
    baseline: Cell<bool>,
}
#[derive(Default)]
pub(super) struct State {
    next: u64,
    current: BTreeMap<u64, Pad>,
    baseline: bool,
    source_retired: bool,
}
impl State {
    pub(super) fn pause(&mut self) {
        self.baseline = true;
    }
    fn retire_source(&mut self) {
        self.pause();
        self.source_retired = true;
    }
    pub(super) fn update(&mut self, samples: Samples) -> Frame {
        let mut frame = Frame {
            unmapped: samples.unmapped,
            ..Default::default()
        };
        // Opaque native keys identify connections only within one backend
        // lifetime. After a terminal failure or the last listener's drop,
        // a new backend can recycle its key namespace. Retire old IDs before
        // observing any new pad; an ordinary visibility pause is different.
        if std::mem::take(&mut self.source_retired) {
            frame
                .events
                .extend(self.current.values().map(|pad| Event::Disconnected(pad.id)));
            self.current.clear();
        }
        let mut next = BTreeMap::new();
        for mut sample in samples.pads.into_iter().take(MAX_PADS) {
            if next.contains_key(&sample.key) {
                continue;
            }
            sample.sanitize();
            let previous = self.current.get(&sample.key);
            let id = previous.map_or_else(
                || {
                    self.next = self
                        .next
                        .checked_add(1)
                        .expect("gamepad identity exhausted");
                    let id = PadId(self.next);
                    frame.events.push(Event::Connected(id));
                    id
                },
                |pad| pad.id,
            );
            if let Some(previous) = previous.filter(|_| !self.baseline) {
                for button in crate::Button::ALL {
                    let i = button as usize;
                    if sample.baseline_buttons & (1 << i) != 0 {
                        continue;
                    }
                    if previous.buttons[i].is_none()
                        && sample.observed_press & (1 << i) != 0
                        && sample.buttons[i].is_some_and(|button| button.pressed)
                    {
                        frame.events.push(Event::Pressed(id, button));
                    } else if let (Some(old), Some(new)) = (previous.buttons[i], sample.buttons[i])
                        && old.pressed != new.pressed
                    {
                        frame.events.push(if new.pressed {
                            Event::Pressed(id, button)
                        } else {
                            Event::Released(id, button)
                        });
                    }
                }
            }
            next.insert(
                sample.key,
                Pad {
                    id,
                    name: sample.name,
                    buttons: sample.buttons,
                    axes: sample.axes,
                },
            );
        }
        for (key, old) in &self.current {
            if !next.contains_key(key) {
                frame.events.push(Event::Disconnected(old.id));
            }
        }
        self.current = next;
        self.baseline = false;
        frame.pads.extend(self.current.values().cloned());
        frame
    }
}

thread_local! { static SESSION: RefCell<Weak<Session>> = const { RefCell::new(Weak::new()) }; }
static NEXT: AtomicU64 = AtomicU64::new(1);

pub(super) struct Session {
    id: u64,
    listeners: RefCell<BTreeMap<u64, Rc<Listener>>>,
    next: Cell<u64>,
    state: RefCell<State>,
    backend: RefCell<Option<Box<dyn Backend>>>,
    factory: RefCell<Factory>,
    ticker: Ticker,
    visibility: Arc<AtomicU64>,
    seen_visibility: Cell<u64>,
    failed: Cell<bool>,
    observer: RefCell<Option<VisibilityObserver>>,
}

impl Session {
    fn real() -> Rc<Self> {
        SESSION.with_borrow_mut(|slot| {
            if let Some(session) = slot.upgrade() {
                return session;
            }
            let session = Self::new(Box::new(system::open), 0);
            *slot = Rc::downgrade(&session);
            session
        })
    }
    pub(super) fn new(factory: Factory, initial_visibility: u64) -> Rc<Self> {
        Rc::new_cyclic(|weak: &Weak<Self>| {
            let tick = weak.clone();
            Self {
                id: NEXT.fetch_add(1, Ordering::Relaxed),
                listeners: RefCell::default(),
                next: Cell::new(0),
                state: RefCell::default(),
                backend: RefCell::new(None),
                factory: RefCell::new(factory),
                ticker: Ticker::new(move |_| {
                    if let Some(session) = tick.upgrade() {
                        session.tick();
                    }
                }),
                visibility: Arc::new(AtomicU64::new(initial_visibility)),
                seen_visibility: Cell::new(initial_visibility),
                failed: Cell::new(false),
                observer: RefCell::new(None),
            }
        })
    }
    fn observe(self: &Rc<Self>) {
        if self.observer.borrow().is_some() {
            return;
        }
        let id = self.id;
        let visibility = self.visibility.clone();
        let observer = visibility::observe_app_visibility(move |value| {
            let encoded = value.revision.saturating_mul(2) | u64::from(value.visible);
            if visibility.fetch_max(encoded, Ordering::AcqRel) >= encoded {
                return;
            }
            // Native hosts may notify from elsewhere; the ticker and backend
            // stay on the subscribing UI thread.
            post_to_ui_thread(move || {
                let session = SESSION.with_borrow(|slot| slot.upgrade());
                if let Some(session) = session.filter(|s| s.id == id) {
                    session.reconcile();
                }
            });
        });
        self.observer.replace(Some(observer));
    }
    pub(super) fn listen(self: &Rc<Self>, callback: Callback) -> Subscription {
        let id = self.next.get();
        self.next.set(
            id.checked_add(1)
                .expect("gamepad listener identity exhausted"),
        );
        self.failed.set(false);
        self.listeners.borrow_mut().insert(
            id,
            Rc::new(Listener {
                callback: RefCell::new(callback),
                baseline: Cell::new(true),
            }),
        );
        self.reconcile();
        Subscription {
            session: self.clone(),
            id,
        }
    }
    pub(super) fn set_visible(&self, visible: bool) {
        let current = self.visibility.load(Ordering::Acquire);
        self.visibility.store(
            (((current >> 1) + 1) * 2) | u64::from(visible),
            Ordering::Release,
        );
        self.reconcile();
    }
    fn visible(&self) -> bool {
        self.visibility.load(Ordering::Acquire) & 1 != 0
    }
    fn reconcile(&self) {
        let visibility = self.visibility.load(Ordering::Acquire);
        if self.seen_visibility.get() != visibility {
            // A synchronous browser lifecycle event may arrive while the
            // backend is being sampled. Reconcile immediately after it returns.
            let Ok(mut backend) = self.backend.try_borrow_mut() else {
                return;
            };
            self.seen_visibility.set(visibility);
            self.state.borrow_mut().pause();
            self.failed.set(false);
            if let Some(backend) = backend.as_mut() {
                backend.suspend();
            }
        }
        let demand = self.visible() && !self.failed.get() && !self.listeners.borrow().is_empty();
        if demand && !self.ticker.is_active() {
            drop(self.ticker.start());
        } else if !demand && self.ticker.is_active() {
            self.ticker.stop();
        }
    }
    fn tick(&self) {
        self.reconcile();
        if !self.visible() || self.failed.get() || self.listeners.borrow().is_empty() {
            return;
        }
        let samples = {
            let mut backend = self.backend.borrow_mut();
            match backend.as_mut() {
                Some(backend) => backend.poll(),
                None => (self.factory.borrow_mut())().and_then(|new| {
                    let backend = backend.insert(new);
                    backend.poll()
                }),
            }
        };
        // If visibility changed while the host was reading, do not publish a
        // hidden sample or compare against it after resume.
        if self.visibility.load(Ordering::Acquire) != self.seen_visibility.get() {
            self.reconcile();
            return;
        }
        let result = samples.map(|samples| self.state.borrow_mut().update(samples));
        if result.is_err() {
            self.state.borrow_mut().pause();
        }
        if matches!(result, Err(DeviceError::Unsupported | DeviceError::Busy)) {
            self.failed.set(true);
            self.backend.borrow_mut().take();
            self.state.borrow_mut().retire_source();
            self.reconcile();
        }
        let listeners: Vec<_> = self.listeners.borrow().keys().copied().collect();
        for id in listeners {
            if !self.visible() {
                break;
            }
            let listener = self.listeners.borrow().get(&id).cloned();
            if let Some(listener) = listener {
                let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let mut callback = listener.callback.borrow_mut();
                    match &result {
                        Ok(frame) if listener.baseline.replace(false) => {
                            let mut first = frame.clone();
                            first.events = frame
                                .pads
                                .iter()
                                .map(|pad| Event::Connected(pad.id))
                                .collect();
                            callback(Ok(&first));
                        }
                        Ok(frame) => callback(Ok(frame)),
                        Err(error) => callback(Err(error)),
                    }
                }));
                if let Err(payload) = failure {
                    let message = payload
                        .downcast_ref::<&str>()
                        .copied()
                        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                        .unwrap_or("game controller callback panicked");
                    FlutterError::report_error(
                        &FlutterErrorDetails::new(message)
                            .library("game controller")
                            .context(ErrorDescription::new("during a game controller callback")),
                    );
                }
            }
        }
    }
}

/// Subscribes on the application UI thread. The returned guard owns the
/// listener; dropping the last guard stops polling and frees native sources.
/// The callback is called before the widget build, once per frame while
/// visible. Errors (including an unsupported backend) are typed.
pub fn subscribe(callback: impl FnMut(Result<&Frame, &DeviceError>) + 'static) -> Subscription {
    let session = Session::real();
    session.observe();
    session.listen(Box::new(callback))
}

#[must_use = "dropping this guard removes the listener"]
pub struct Subscription {
    session: Rc<Session>,
    id: u64,
}
impl Drop for Subscription {
    fn drop(&mut self) {
        self.session.listeners.borrow_mut().remove(&self.id);
        if self.session.listeners.borrow().is_empty() {
            self.session.ticker.stop();
            self.session.backend.borrow_mut().take();
            self.session.state.borrow_mut().retire_source();
            self.session.observer.borrow_mut().take();
        }
    }
}
