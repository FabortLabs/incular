//! State-dependent widget values, without a design-system dependency.

use std::{
    cell::Cell,
    fmt,
    hash::{DefaultHasher, Hash, Hasher},
    ops::{BitAnd, BitOr, Not},
    rc::Rc,
};

use incular_core::{
    ChangeNotifier, ChangeNotifierSubscription, Color, Lerp, debug_format_double,
    reactivity::assert_mutation_allowed,
};
#[cfg(debug_assertions)]
use {incular_core::memory::allocations::ObjectLifetime, std::cell::RefCell};

use crate::{BorderSide, MouseCursor, RoundedRectangleBorder};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum WidgetState {
    Hovered,
    Focused,
    Pressed,
    Dragged,
    Selected,
    ScrolledUnder,
    Disabled,
    Error,
}

impl WidgetState {
    pub const ANY: WidgetStatesConstraint = WidgetStatesConstraint::Any;
}

/// Set membership is independent of order; iteration preserves insertion.
#[derive(Clone, Copy, Debug)]
pub struct WidgetStates {
    bits: u8,
    ordered: [WidgetState; 8],
    len: u8,
}

impl Default for WidgetStates {
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for WidgetStates {
    fn eq(&self, other: &Self) -> bool {
        self.bits == other.bits
    }
}

impl Eq for WidgetStates {}

impl WidgetStates {
    pub const fn new() -> Self {
        Self {
            bits: 0,
            ordered: [WidgetState::Hovered; 8],
            len: 0,
        }
    }

    pub const fn contains(self, state: WidgetState) -> bool {
        self.bits & (1 << state as u8) != 0
    }

    #[must_use]
    pub fn with(mut self, state: WidgetState) -> Self {
        if !self.contains(state) {
            self.bits |= 1 << state as u8;
            self.ordered[usize::from(self.len)] = state;
            self.len += 1;
        }
        self
    }

    /// Removes the state without changing the order of surviving entries.
    #[must_use]
    pub fn without(mut self, state: WidgetState) -> Self {
        if self.contains(state) {
            let len = usize::from(self.len);
            let index = self.ordered[..len]
                .iter()
                .position(|candidate| *candidate == state)
                .expect("a set bit corresponds to an ordered member");
            self.ordered.copy_within(index + 1..len, index);
            self.ordered[len - 1] = WidgetState::Hovered;
            self.bits &= !(1 << state as u8);
            self.len -= 1;
        }
        self
    }

    pub fn iter(self) -> impl ExactSizeIterator<Item = WidgetState> {
        self.ordered.into_iter().take(usize::from(self.len))
    }
}

impl FromIterator<WidgetState> for WidgetStates {
    fn from_iter<I: IntoIterator<Item = WidgetState>>(states: I) -> Self {
        states.into_iter().fold(Self::new(), Self::with)
    }
}

struct WidgetStatesControllerInner {
    states: Cell<WidgetStates>,
    changed: ChangeNotifier,
    #[cfg(debug_assertions)]
    allocation: RefCell<Option<ObjectLifetime>>,
}

/// A listenable set of widget states. Cloned handles share one value,
/// listener list and lifetime. This controller does not change the state of
/// a widget directly; widgets can read it or listen for state changes.
#[derive(Clone)]
pub struct WidgetStatesController(Rc<WidgetStatesControllerInner>);

impl Default for WidgetStatesController {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for WidgetStatesController {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WidgetStatesController")
            .field("value", &self.0.states.get())
            .finish()
    }
}

impl WidgetStatesController {
    #[must_use]
    pub fn new() -> Self {
        Self::with_value(WidgetStates::new())
    }

    #[must_use]
    pub fn with_value(value: WidgetStates) -> Self {
        Self(Rc::new(WidgetStatesControllerInner {
            states: Cell::new(value),
            changed: ChangeNotifier::new(),
            #[cfg(debug_assertions)]
            allocation: RefCell::new(ObjectLifetime::new_if_observed(
                "widgets",
                "WidgetStatesController",
            )),
        }))
    }

    /// Returns a snapshot and records a dependency if called during build.
    #[must_use]
    pub fn value(&self) -> WidgetStates {
        self.0.changed.track();
        self.0.states.get()
    }

    /// Inserts or removes one state. Returns whether membership changed.
    pub fn update(&self, state: WidgetState, add: bool) -> bool {
        let _ = self.0.changed.debug_assert_not_disposed();
        let old = self.0.states.get();
        if old.contains(state) == add {
            return false;
        }
        self.replace(if add {
            old.with(state)
        } else {
            old.without(state)
        });
        true
    }

    /// Replaces the value, notifying only if membership or iteration order
    /// changes. The value is stored by copy and never aliases caller state.
    pub fn set_value(&self, value: WidgetStates) -> bool {
        let _ = self.0.changed.debug_assert_not_disposed();
        if self.0.states.get().iter().eq(value.iter()) {
            return false;
        }
        self.replace(value);
        true
    }

    fn replace(&self, value: WidgetStates) {
        assert_mutation_allowed();
        self.0.states.set(value);
        self.0.changed.notify_listeners();
    }

    pub fn add_listener(&self, listener: impl Fn() + 'static) -> ChangeNotifierSubscription {
        self.0.changed.add_listener(listener)
    }

    /// Releases subscriptions and reports disposal for all shared handles.
    pub fn dispose(&self) {
        self.0.changed.dispose();
        #[cfg(debug_assertions)]
        {
            let lifetime = self.0.allocation.borrow_mut().take();
            drop(lifetime);
        }
    }
}

/// A structural boolean expression over the states of one widget.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum WidgetStatesConstraint {
    Any,
    State(WidgetState),
    And(Rc<(Self, Self)>),
    Or(Rc<(Self, Self)>),
    Not(Rc<Self>),
}

impl WidgetStatesConstraint {
    pub fn is_satisfied_by(&self, states: WidgetStates) -> bool {
        match self {
            Self::Any => true,
            Self::State(state) => states.contains(*state),
            Self::And(both) => both.0.is_satisfied_by(states) && both.1.is_satisfied_by(states),
            Self::Or(either) => {
                either.0.is_satisfied_by(states) || either.1.is_satisfied_by(states)
            }
            Self::Not(other) => !other.is_satisfied_by(states),
        }
    }
}

impl From<WidgetState> for WidgetStatesConstraint {
    fn from(state: WidgetState) -> Self {
        Self::State(state)
    }
}

macro_rules! constraint_operation {
    ($trait:ident, $operation:ident, $variant:ident) => {
        impl<R: Into<WidgetStatesConstraint>> $trait<R> for WidgetStatesConstraint {
            type Output = Self;
            fn $operation(self, right: R) -> Self {
                Self::$variant(Rc::new((self, right.into())))
            }
        }
        impl<R: Into<WidgetStatesConstraint>> $trait<R> for WidgetState {
            type Output = WidgetStatesConstraint;
            fn $operation(self, right: R) -> Self::Output {
                WidgetStatesConstraint::from(self).$operation(right)
            }
        }
    };
}
constraint_operation!(BitOr, bitor, Or);
constraint_operation!(BitAnd, bitand, And);

impl Not for WidgetStatesConstraint {
    type Output = Self;
    fn not(self) -> Self {
        Self::Not(Rc::new(self))
    }
}

impl Not for WidgetState {
    type Output = WidgetStatesConstraint;
    fn not(self) -> Self::Output {
        !WidgetStatesConstraint::from(self)
    }
}

type Entries<T> = Rc<[(WidgetStatesConstraint, T)]>;

/// Maps ordered state constraints to values, without a design-system
/// dependency. Resolution uses the first matching constraint, while
/// equality and hashing compare the mapping independent of order.
#[derive(Clone)]
pub struct WidgetStateMapper<T> {
    entries: Entries<T>,
    fallback: Option<T>,
}

impl<T> WidgetStateMapper<T> {
    pub fn new(entries: impl IntoIterator<Item = (WidgetStatesConstraint, T)>) -> Self {
        Self::with_fallback(entries, None)
    }

    fn with_fallback(
        entries: impl IntoIterator<Item = (WidgetStatesConstraint, T)>,
        fallback: Option<T>,
    ) -> Self {
        let mut unique: Vec<(WidgetStatesConstraint, T)> = Vec::new();
        for (key, value) in entries {
            if let Some((_, previous)) = unique.iter_mut().find(|(candidate, _)| *candidate == key)
            {
                *previous = value;
            } else {
                unique.push((key, value));
            }
        }
        Self {
            entries: unique.into(),
            fallback,
        }
    }
}

impl<T> WidgetStateMapper<Option<T>> {
    /// Unmatched states resolve to `None` instead of requiring an ANY rule.
    pub fn new_nullable(
        entries: impl IntoIterator<Item = (WidgetStatesConstraint, Option<T>)>,
    ) -> Self {
        Self::with_fallback(entries, Some(None))
    }
}

impl<T: Clone> WidgetStateMapper<T> {
    pub fn maybe_resolve(&self, states: WidgetStates) -> Option<T> {
        self.entries
            .iter()
            .find(|(constraint, _)| constraint.is_satisfied_by(states))
            .map(|(_, value)| value.clone())
            .or_else(|| self.fallback.clone())
    }

    /// Resolves the first matching rule.
    ///
    /// # Panics
    /// Panics for unmatched states without a nullable fallback.
    pub fn resolve(&self, states: WidgetStates) -> T {
        self.maybe_resolve(states)
            .expect("no WidgetStateMapper entry matched")
    }
}

impl<T: PartialEq> PartialEq for WidgetStateMapper<T> {
    fn eq(&self, other: &Self) -> bool {
        self.fallback == other.fallback
            && self.entries.len() == other.entries.len()
            && self.entries.iter().all(|(key, value)| {
                other
                    .entries
                    .iter()
                    .any(|(other_key, other_value)| key == other_key && value == other_value)
            })
    }
}

impl<T: Eq> Eq for WidgetStateMapper<T> {}

impl<T: Hash> Hash for WidgetStateMapper<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let entries = self.entries.iter().fold(0u64, |sum, entry| {
            let mut entry_hash = DefaultHasher::new();
            entry.hash(&mut entry_hash);
            sum.wrapping_add(entry_hash.finish())
        });
        self.entries.len().hash(state);
        entries.hash(state);
        self.fallback.hash(state);
    }
}

impl<T: fmt::Debug> fmt::Debug for WidgetStateMapper<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("WidgetStateMapper")
            .field(&self.entries)
            .finish()
    }
}

#[derive(Clone)]
enum Property<T> {
    All(T),
    Map(WidgetStateMapper<T>),
    Resolver(Rc<dyn Fn(WidgetStates) -> T>),
}

/// Supplies a value for every state, a first-matching ordered map, or a
/// custom resolver. These are widgets primitives, not Material policies.
#[derive(Clone)]
pub struct WidgetStateProperty<T>(Property<T>);

impl<T> WidgetStateProperty<T> {
    pub const fn all(value: T) -> Self {
        Self(Property::All(value))
    }

    pub fn resolve_with(resolver: impl Fn(WidgetStates) -> T + 'static) -> Self {
        Self(Property::Resolver(Rc::new(resolver)))
    }

    pub fn from_map(entries: impl IntoIterator<Item = (WidgetStatesConstraint, T)>) -> Self {
        WidgetStateMapper::new(entries).into()
    }
}

impl<T> From<WidgetStateMapper<T>> for WidgetStateProperty<T> {
    fn from(mapper: WidgetStateMapper<T>) -> Self {
        Self(Property::Map(mapper))
    }
}

impl<T> WidgetStateProperty<Option<T>> {
    /// Like Flutter's nullable map: unmatched states resolve to null.
    pub fn from_nullable_map(
        entries: impl IntoIterator<Item = (WidgetStatesConstraint, Option<T>)>,
    ) -> Self {
        WidgetStateMapper::new_nullable(entries).into()
    }
}

impl<T: Clone> WidgetStateProperty<T> {
    pub fn maybe_resolve(&self, states: WidgetStates) -> Option<T> {
        match &self.0 {
            Property::All(value) => Some(value.clone()),
            Property::Resolver(resolver) => Some(resolver(states)),
            Property::Map(mapper) => mapper.maybe_resolve(states),
        }
    }

    /// # Panics
    /// A nonnullable map must provide a matching state or an ANY fallback.
    pub fn resolve(&self, states: WidgetStates) -> T {
        self.maybe_resolve(states)
            .expect("no WidgetStateProperty map entry matched")
    }

    pub fn lerp<U>(
        start: Option<Self>,
        end: Option<Self>,
        t: f32,
        interpolate: impl Fn(Option<T>, Option<T>, f32) -> U + 'static,
    ) -> Option<WidgetStateProperty<U>>
    where
        T: 'static,
    {
        if start.is_none() && end.is_none() {
            return None;
        }
        Some(WidgetStateProperty::resolve_with(move |states| {
            interpolate(
                start.as_ref().map(|property| property.resolve(states)),
                end.as_ref().map(|property| property.resolve(states)),
                t,
            )
        }))
    }
}

impl<T: PartialEq> PartialEq for WidgetStateProperty<T> {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Property::All(left), Property::All(right)) => left == right,
            (Property::Resolver(left), Property::Resolver(right)) => Rc::ptr_eq(left, right),
            (Property::Map(left), Property::Map(right)) => left == right,
            _ => false,
        }
    }
}

impl<T: fmt::Debug> fmt::Debug for WidgetStateProperty<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Property::All(value) => f
                .debug_tuple("WidgetStatePropertyAll")
                .field(value)
                .finish(),
            Property::Map(mapper) => fmt::Debug::fmt(mapper, f),
            Property::Resolver(_) => f.write_str("WidgetStateProperty(..)"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WidgetStatePropertyAll<T>(pub T);

impl<T: Clone> WidgetStatePropertyAll<T> {
    pub fn resolve(&self, _: WidgetStates) -> T {
        self.0.clone()
    }
}

impl<T> From<WidgetStatePropertyAll<T>> for WidgetStateProperty<T> {
    fn from(value: WidgetStatePropertyAll<T>) -> Self {
        Self::all(value.0)
    }
}

/// Formats the wrapped value using the framework's diagnostic conventions.
pub trait WidgetStateDiagnostic {
    fn fmt_widget_state_value(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result;
}

impl<T: WidgetStateDiagnostic> fmt::Display for WidgetStatePropertyAll<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WidgetStatePropertyAll(")?;
        self.0.fmt_widget_state_value(f)?;
        f.write_str(")")
    }
}

impl<T: WidgetStateDiagnostic> WidgetStateDiagnostic for Option<T> {
    fn fmt_widget_state_value(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Some(value) => value.fmt_widget_state_value(f),
            None => f.write_str("null"),
        }
    }
}

impl WidgetStateDiagnostic for f64 {
    fn fmt_widget_state_value(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&debug_format_double(Some(*self)))
    }
}

impl WidgetStateDiagnostic for f32 {
    fn fmt_widget_state_value(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f64::from(*self).fmt_widget_state_value(f)
    }
}

impl WidgetStateDiagnostic for Color {
    fn fmt_widget_state_value(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let channel = |value| f64::from(value) / 255.;
        write!(
            f,
            "Color(alpha: {:.4}, red: {:.4}, green: {:.4}, blue: {:.4}, colorSpace: ColorSpace.sRGB)",
            channel(self.alpha),
            channel(self.red),
            channel(self.green),
            channel(self.blue)
        )
    }
}

pub type WidgetStateColor = WidgetStateProperty<Color>;
pub type WidgetStateMouseCursor = WidgetStateProperty<MouseCursor>;

impl WidgetStateProperty<MouseCursor> {
    /// The pointing hand, or the arrow while disabled.
    #[must_use]
    pub fn clickable() -> Self {
        Self::resolve_with(|states| cursor_unless_disabled(states, MouseCursor::Click))
    }

    /// The pointing hand in a browser and the arrow elsewhere, as native
    /// buttons do, or the arrow while disabled.
    #[must_use]
    pub fn adaptive_clickable() -> Self {
        if cfg!(target_family = "wasm") {
            Self::clickable()
        } else {
            Self::all(MouseCursor::Basic)
        }
    }

    /// The text cursor, or the arrow while disabled.
    #[must_use]
    pub fn textable() -> Self {
        Self::resolve_with(|states| cursor_unless_disabled(states, MouseCursor::Text))
    }
}

fn cursor_unless_disabled(states: WidgetStates, cursor: MouseCursor) -> MouseCursor {
    if states.contains(WidgetState::Disabled) {
        MouseCursor::Basic
    } else {
        cursor
    }
}

pub type WidgetStateOutlinedBorder<T = RoundedRectangleBorder> = WidgetStateProperty<T>;
pub type WidgetStateTextStyle = WidgetStateProperty<incular_text::TextStyle>;

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetStateBorderSide(WidgetStateProperty<Option<BorderSide>>);

impl WidgetStateBorderSide {
    pub fn from_map(
        entries: impl IntoIterator<Item = (WidgetStatesConstraint, BorderSide)>,
    ) -> Self {
        Self(WidgetStateProperty::from_nullable_map(
            entries
                .into_iter()
                .map(|(constraint, value)| (constraint, Some(value))),
        ))
    }

    pub fn resolve(&self, states: WidgetStates) -> Option<BorderSide> {
        self.0.resolve(states)
    }

    pub fn lerp(
        start: Option<WidgetStateProperty<Option<BorderSide>>>,
        end: Option<WidgetStateProperty<Option<BorderSide>>>,
        t: f32,
    ) -> Option<Self> {
        WidgetStateProperty::lerp(start, end, t, |start, end, t| {
            let transparent = |side: BorderSide| {
                BorderSide::solid(
                    Color {
                        alpha: 0,
                        ..side.color
                    },
                    0.,
                )
            };
            match (start.flatten(), end.flatten()) {
                (None, None) => None,
                (Some(a), None) => Some(a.lerp(&transparent(a), t)),
                (None, Some(b)) => Some(transparent(b).lerp(&b, t)),
                (Some(a), Some(b)) => Some(a.lerp(&b, t)),
            }
        })
        .map(Self)
    }
}
