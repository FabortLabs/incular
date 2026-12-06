//! Passive window-level subscriptions for the legacy raw-key route.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    rc::{Rc, Weak},
};

use incular_core::{
    Code, HardwareKeyboardState, KeyState, KeyboardEvent, KeyboardKey, Location,
    LogicalKeyboardKey, NamedKey, PhysicalKeyboardKey,
};
use incular_widgets::{
    RawKeyDelivery, RawKeyEvent, RawKeyPlatformData, RawKeyboardListenerError, RawKeyboardModifier,
    RawKeyboardSide, internal::WidgetTree,
};

struct Registration<F: ?Sized> {
    order: u64,
    active: Cell<bool>,
    callback: F,
}

type Listener = Rc<Registration<dyn Fn(&RawKeyEvent)>>;
type List = RefCell<Rc<Vec<Listener>>>;

#[derive(Default)]
pub(crate) struct RawKeyboardListeners(Option<Rc<List>>);

impl RawKeyboardListeners {
    pub(crate) fn add(
        &mut self,
        order: u64,
        listener: impl Fn(&RawKeyEvent) + 'static,
    ) -> RawKeyboardSubscription {
        let listeners = self.0.get_or_insert_with(Rc::default);
        let listener: Listener = Rc::new(Registration {
            order,
            active: Cell::new(true),
            callback: listener,
        });
        Rc::make_mut(&mut listeners.borrow_mut()).push(listener.clone());
        RawKeyboardSubscription {
            listener,
            registry: Rc::downgrade(listeners),
        }
    }

    pub(crate) fn dispatch(
        &self,
        tree: &WidgetTree,
        event: &KeyboardEvent,
        delivery: RawKeyDelivery<'_>,
        mut report: impl FnMut(RawKeyboardListenerError),
    ) {
        let registry = self.0.as_ref().map(|registry| registry.borrow().clone());
        let listeners = registry.as_deref().map_or(&[][..], Vec::as_slice);
        let mounted = tree.hosted_raw_observers();
        if listeners.is_empty() && mounted.is_empty() {
            return;
        }
        let portable;
        let raw = match delivery {
            RawKeyDelivery::Absent => return,
            RawKeyDelivery::Supplied(raw) => raw,
            RawKeyDelivery::Mirror => {
                portable = RawKeyEvent::from(event.clone());
                &portable
            }
        };
        let mut mounted = mounted.iter().peekable();
        for listener in listeners {
            while mounted.peek().is_some_and(|entry| entry.0 < listener.order) {
                let &(_, id) = mounted.next().expect("peeked mounted raw listener");
                if let Some(error) = tree.notify_hosted_raw_observer(id, raw) {
                    report(error);
                }
            }
            // A snapshot fixes the order, but a raw listener removed
            // before its turn must not receive this event.
            if listener.active.get()
                && let Some(error) =
                    RawKeyboardListenerError::catch(raw, || (listener.callback)(raw))
            {
                report(error);
            }
        }
        for &(_, id) in mounted {
            if let Some(error) = tree.notify_hosted_raw_observer(id, raw) {
                report(error);
            }
        }
    }
}

/// Removes one raw-key registration on drop. Adding the same callback
/// again creates a separate registration that survives the first drop.
#[must_use = "keep the subscription to receive raw keyboard events"]
pub struct RawKeyboardSubscription {
    listener: Listener,
    registry: Weak<List>,
}

impl Drop for RawKeyboardSubscription {
    fn drop(&mut self) {
        self.listener.active.set(false);
        if let Some(registry) = self.registry.upgrade() {
            Rc::make_mut(&mut registry.borrow_mut())
                .retain(|listener| !Rc::ptr_eq(listener, &self.listener));
        }
    }
}

/// Pressed state of explicitly supplied legacy platform packets. Kept
/// separate from normalized hardware events: inferred modifier keys are
/// visible here but are not dispatched as extra hardware events.
#[derive(Debug, Default)]
pub struct LegacyRawKeyboardState {
    pressed: BTreeMap<u64, LogicalKeyboardKey>,
    filter: LegacyRawPacketFilter,
}

/// A supplied legacy packet contradicted its own reconciled pressed state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LegacyRawKeyboardError {
    #[error("Attempted to send a key down event when no keys are in keysPressed")]
    EmptyPressedKeysOnKeyDown,
}

#[derive(Debug, Default)]
pub(crate) struct LegacyRawPacketFilter {
    skipped_by_physical: BTreeSet<u64>,
}

impl LegacyRawPacketFilter {
    pub(crate) fn admits(&mut self, raw: &RawKeyEvent) -> bool {
        let (key, should_dispatch_down) = match raw.data() {
            Some(RawKeyPlatformData::Windows(data)) => (
                data.flutter_physical_key_id(),
                data.should_dispatch_key_down(),
            ),
            Some(RawKeyPlatformData::Apple(data)) if data.platform.is_macos() => {
                (data.flutter_physical_key_id(), data.should_dispatch())
            }
            _ => return true,
        };
        if raw.is_key_down() && !should_dispatch_down {
            self.skipped_by_physical.insert(key);
            return false;
        }
        let was_skipped = self.skipped_by_physical.remove(&key);
        raw.is_key_down() || !was_skipped
    }
}

impl LegacyRawKeyboardState {
    #[must_use]
    pub fn logical_keys_pressed(&self) -> BTreeSet<LogicalKeyboardKey> {
        self.pressed.values().copied().collect()
    }

    /// Physical IDs can include the platform fallback planes, not just USB.
    pub fn physical_keys_pressed(&self) -> impl ExactSizeIterator<Item = u64> + '_ {
        self.pressed.keys().copied()
    }

    #[must_use]
    pub fn look_up_layout(&self, physical_id: u64) -> Option<LogicalKeyboardKey> {
        self.pressed.get(&physical_id).copied()
    }

    pub fn clear(&mut self) {
        self.pressed.clear();
    }

    /// Prepares repeat from the previous physical pressed state. Windows
    /// IME-only downs also suppress their matching physical release.
    pub(crate) fn prepare_raw(&mut self, raw: &mut RawKeyEvent) -> bool {
        if !self.filter.admits(raw) {
            return false;
        }
        let key = match raw.data() {
            Some(RawKeyPlatformData::Windows(data)) => data.flutter_physical_key_id(),
            Some(RawKeyPlatformData::Android(data)) => data.flutter_physical_key_id(),
            Some(RawKeyPlatformData::Apple(data)) => data.flutter_physical_key_id(),
            Some(RawKeyPlatformData::Linux(data)) => data.flutter_physical_key_id(),
            _ => return true,
        };
        raw.set_repeat(raw.is_key_down() && self.pressed.contains_key(&key));
        true
    }

    /// Reconciles a platform packet with the pressed state. Returns an error
    /// if a down leaves no keys pressed; the reconciled state is retained.
    pub fn observe_checked(&mut self, event: &RawKeyEvent) -> Result<(), LegacyRawKeyboardError> {
        use LogicalKeyboardKey as L;
        use PhysicalKeyboardKey as P;
        use RawKeyboardModifier as M;
        use RawKeyboardSide as S;
        let Some(data) = event.data() else {
            return Ok(());
        };
        let (physical, logical) = match data {
            RawKeyPlatformData::Android(data) => {
                (data.flutter_physical_key_id(), data.flutter_logical_key())
            }
            RawKeyPlatformData::Apple(data) => {
                (data.flutter_physical_key_id(), data.flutter_logical_key())
            }
            RawKeyPlatformData::Fuchsia(data) => {
                (data.flutter_physical_key_id(), data.flutter_logical_key())
            }
            RawKeyPlatformData::Linux(data) => {
                (data.flutter_physical_key_id(), data.flutter_logical_key())
            }
            RawKeyPlatformData::Web(data) => {
                (data.flutter_physical_key_id(), data.flutter_logical_key())
            }
            RawKeyPlatformData::Windows(data) => {
                (data.flutter_physical_key_id(), data.flutter_logical_key())
            }
            _ => return Ok(()),
        };
        if event.is_key_down() {
            self.pressed.insert(physical, logical);
        } else {
            self.pressed.remove(&physical);
        }
        let mut primary_modifier = None;
        for (modifier, left, right) in [
            (
                M::Shift,
                (P::SHIFT_LEFT, L::SHIFT_LEFT),
                (P::SHIFT_RIGHT, L::SHIFT_RIGHT),
            ),
            (
                M::Alt,
                (P::ALT_LEFT, L::ALT_LEFT),
                (P::ALT_RIGHT, L::ALT_RIGHT),
            ),
            (
                M::Control,
                (P::CONTROL_LEFT, L::CONTROL_LEFT),
                (P::CONTROL_RIGHT, L::CONTROL_RIGHT),
            ),
            (
                M::Meta,
                (P::META_LEFT, L::META_LEFT),
                (P::META_RIGHT, L::META_RIGHT),
            ),
        ] {
            let left = (usb(left.0), left.1);
            let right = (usb(right.0), right.1);
            if let Some((_, default)) = [left, right].into_iter().find(|c| c.0 == physical) {
                primary_modifier = Some(default);
            }
            match data {
                RawKeyPlatformData::Android(data) => {
                    let side = data.pressed_modifier_side(modifier);
                    self.set_modifier(left, matches!(side, Some(S::Left | S::All)));
                    self.set_modifier(right, matches!(side, Some(S::Right | S::All)));
                }

                RawKeyPlatformData::Apple(data) => {
                    self.set_modifier(left, data.is_modifier_pressed(modifier, S::Left));
                    self.set_modifier(right, data.is_modifier_pressed(modifier, S::Right));
                }
                RawKeyPlatformData::Fuchsia(data) => {
                    self.set_modifier(left, data.is_modifier_pressed(modifier, S::Left));
                    self.set_modifier(right, data.is_modifier_pressed(modifier, S::Right));
                }
                RawKeyPlatformData::Windows(data) => {
                    self.set_modifier(left, data.is_modifier_pressed(modifier, S::Left));
                    self.set_modifier(right, data.is_modifier_pressed(modifier, S::Right));
                }
                RawKeyPlatformData::Linux(data) => {
                    let pressed = data.is_modifier_pressed(modifier, S::Any);
                    self.set_modifier(left, pressed);
                    self.set_modifier(right, pressed);
                }
                RawKeyPlatformData::Web(data) => {
                    if data.is_modifier_pressed(modifier, S::Any) {
                        if !self.pressed.contains_key(&left.0)
                            && !self.pressed.contains_key(&right.0)
                        {
                            self.pressed.insert(left.0, left.1);
                        }
                    } else {
                        self.set_modifier(left, false);
                        self.set_modifier(right, false);
                    }
                }
                _ => unreachable!("unsupported raw packets returned before modifier processing"),
            }
        }
        for (modifier, key, default) in [
            (M::CapsLock, P::CAPS_LOCK, L::CAPS_LOCK),
            (M::NumLock, P::NUM_LOCK, L::NUM_LOCK),
            (M::ScrollLock, P::SCROLL_LOCK, L::SCROLL_LOCK),
        ] {
            let key = usb(key);
            if key == physical {
                primary_modifier = Some(default);
            }
            match data {
                RawKeyPlatformData::Android(data) => {
                    self.set_modifier((key, default), data.is_modifier_pressed(modifier, S::Any));
                }

                RawKeyPlatformData::Apple(data) => {
                    self.set_modifier((key, default), data.is_modifier_pressed(modifier, S::Any));
                }
                RawKeyPlatformData::Fuchsia(data) => {
                    self.set_modifier((key, default), data.is_modifier_pressed(modifier, S::Any));
                }
                RawKeyPlatformData::Windows(data) => {
                    self.set_modifier((key, default), data.is_modifier_pressed(modifier, S::Any));
                }
                RawKeyPlatformData::Linux(data) => {
                    let pressed = data.is_modifier_pressed(modifier, S::Any);
                    let remapped_caps = modifier == M::CapsLock
                        && self
                            .pressed
                            .get(&key)
                            .is_some_and(|logical| *logical != default);
                    if pressed || !remapped_caps {
                        self.set_modifier((key, default), pressed);
                    }
                }
                RawKeyPlatformData::Web(data) => {
                    let remapped_caps = modifier == M::CapsLock
                        && self
                            .pressed
                            .get(&key)
                            .is_some_and(|logical| *logical != default);
                    // A Web lock mask has no supported fallback key on Any.
                    if !remapped_caps && !data.is_modifier_pressed(modifier, S::Any) {
                        self.pressed.remove(&key);
                    }
                }
                _ => unreachable!("unsupported raw packets returned before modifier processing"),
            }
        }
        match data {
            RawKeyPlatformData::Android(data) => {
                self.set_modifier(
                    (usb(P::FN), L::FN),
                    data.is_modifier_pressed(M::Function, S::Any),
                );
                // Android can omit the event's own modifier flag even on
                // a genuine press. The physical transition remains valid.
                if event.is_key_down()
                    && let Some(default) = primary_modifier
                {
                    self.pressed.entry(physical).or_insert(default);
                }
            }
            RawKeyPlatformData::Apple(data) => {
                if !data.platform.is_macos() {
                    self.pressed.remove(&usb(P::FN));
                    if event.is_key_down()
                        && let Some(default) = primary_modifier
                    {
                        self.pressed.entry(physical).or_insert(default);
                    }
                }
            }
            RawKeyPlatformData::Fuchsia(_) => {}
            _ => {
                self.pressed.remove(&usb(P::FN));
            }
        }
        if matches!(data, RawKeyPlatformData::Linux(_))
            && event.is_key_down()
            && physical == usb(P::ALT_RIGHT)
        {
            // GTK can press AltRight with an ISO Level3 code and no Alt bit.
            self.pressed.entry(physical).or_insert(L::ALT_RIGHT);
        }
        if matches!(data, RawKeyPlatformData::Web(_)) {
            // Real AltRight may represent browser AltGraph even if the
            // packet does not flag the key as a modifier.
            if event.is_key_down() && physical == usb(P::ALT_RIGHT) {
                self.pressed.entry(physical).or_insert(logical);
            }
        }
        if event.is_key_down() && self.pressed.is_empty() {
            return Err(LegacyRawKeyboardError::EmptyPressedKeysOnKeyDown);
        }
        Ok(())
    }

    /// Project only known modifiers: unfamiliar legacy physical IDs
    /// cannot be represented faithfully by one portable Unidentified code.
    pub(crate) fn modifier_corrections(
        &self,
        hardware: &HardwareKeyboardState,
        main: &KeyboardEvent,
    ) -> Vec<KeyboardEvent> {
        let mut corrections = Vec::new();
        for state in [KeyState::Up, KeyState::Down] {
            for &(physical, code, key, location) in MODIFIER_PROJECTION {
                if code == main.code {
                    continue;
                }
                let wanted = self.pressed.contains_key(&usb(physical));
                if wanted == state.is_down() && hardware.is_physical_key_pressed(code) != wanted {
                    corrections.push(KeyboardEvent {
                        key: KeyboardKey::Named(key),
                        code,
                        location,
                        state,
                        modifiers: main.modifiers,
                        repeat: false,
                        is_composing: false,
                    });
                }
            }
        }
        corrections
    }

    /// A supplied raw down can itself be absent from the authoritative
    /// pressed snapshot. Deliver its down first, then synthesize its up.
    pub(crate) fn trailing_modifier_release(
        &self,
        raw: &RawKeyEvent,
        main: &KeyboardEvent,
    ) -> Option<KeyboardEvent> {
        if !main.state.is_down()
            || !matches!(
                raw.data(),
                Some(
                    RawKeyPlatformData::Android(_)
                        | RawKeyPlatformData::Apple(_)
                        | RawKeyPlatformData::Fuchsia(_)
                        | RawKeyPlatformData::Linux(_)
                        | RawKeyPlatformData::Web(_)
                        | RawKeyPlatformData::Windows(_)
                )
            )
        {
            return None;
        }
        let &(physical, _, _, _) = MODIFIER_PROJECTION
            .iter()
            .find(|(_, code, _, _)| *code == main.code)?;
        if self.pressed.contains_key(&usb(physical)) {
            return None;
        }
        let mut release = main.clone();
        release.state = KeyState::Up;
        release.repeat = false;
        Some(release)
    }

    fn set_modifier(&mut self, (physical, logical): (u64, LogicalKeyboardKey), down: bool) {
        if down {
            self.pressed.insert(physical, logical);
        } else {
            self.pressed.remove(&physical);
        }
    }
}

const fn usb(key: PhysicalKeyboardKey) -> u64 {
    key.usb_hid_usage() as u64
}

use PhysicalKeyboardKey as Physical;
const MODIFIER_PROJECTION: &[(Physical, Code, NamedKey, Location)] = &[
    (Physical::FN, Code::Fn, NamedKey::Fn, Location::Standard),
    (
        Physical::SHIFT_LEFT,
        Code::ShiftLeft,
        NamedKey::Shift,
        Location::Left,
    ),
    (
        Physical::SHIFT_RIGHT,
        Code::ShiftRight,
        NamedKey::Shift,
        Location::Right,
    ),
    (
        Physical::CONTROL_LEFT,
        Code::ControlLeft,
        NamedKey::Control,
        Location::Left,
    ),
    (
        Physical::CONTROL_RIGHT,
        Code::ControlRight,
        NamedKey::Control,
        Location::Right,
    ),
    (
        Physical::ALT_LEFT,
        Code::AltLeft,
        NamedKey::Alt,
        Location::Left,
    ),
    (
        Physical::ALT_RIGHT,
        Code::AltRight,
        NamedKey::Alt,
        Location::Right,
    ),
    (
        Physical::META_LEFT,
        Code::MetaLeft,
        NamedKey::Meta,
        Location::Left,
    ),
    (
        Physical::META_RIGHT,
        Code::MetaRight,
        NamedKey::Meta,
        Location::Right,
    ),
    (
        Physical::CAPS_LOCK,
        Code::CapsLock,
        NamedKey::CapsLock,
        Location::Standard,
    ),
    (
        Physical::NUM_LOCK,
        Code::NumLock,
        NamedKey::NumLock,
        Location::Numpad,
    ),
    (
        Physical::SCROLL_LOCK,
        Code::ScrollLock,
        NamedKey::ScrollLock,
        Location::Standard,
    ),
];
