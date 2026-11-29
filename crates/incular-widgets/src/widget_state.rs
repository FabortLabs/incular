//! State-dependent widget values, without a design-system dependency.

use std::{
    fmt,
    ops::{BitAnd, BitOr, Not},
    rc::Rc,
};

use incular_core::{Color, Lerp, debug_format_double};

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

    pub fn iter(self) -> impl ExactSizeIterator<Item = WidgetState> {
        self.ordered.into_iter().take(usize::from(self.len))
    }
}

impl FromIterator<WidgetState> for WidgetStates {
    fn from_iter<I: IntoIterator<Item = WidgetState>>(states: I) -> Self {
        states.into_iter().fold(Self::new(), Self::with)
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

#[derive(Clone)]
enum Property<T> {
    All(T),
    Map {
        entries: Entries<T>,
        fallback: Option<T>,
    },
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
        Self::map_with_fallback(entries, None)
    }

    fn map_with_fallback(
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
        Self(Property::Map {
            entries: unique.into(),
            fallback,
        })
    }
}

impl<T> WidgetStateProperty<Option<T>> {
    /// Like Flutter's nullable map: unmatched states resolve to null.
    pub fn from_nullable_map(
        entries: impl IntoIterator<Item = (WidgetStatesConstraint, Option<T>)>,
    ) -> Self {
        Self::map_with_fallback(entries, Some(None))
    }
}

impl<T: Clone> WidgetStateProperty<T> {
    pub fn maybe_resolve(&self, states: WidgetStates) -> Option<T> {
        match &self.0 {
            Property::All(value) => Some(value.clone()),
            Property::Resolver(resolver) => Some(resolver(states)),
            Property::Map { entries, fallback } => entries
                .iter()
                .find(|(constraint, _)| constraint.is_satisfied_by(states))
                .map(|(_, value)| value.clone())
                .or_else(|| fallback.clone()),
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
            (
                Property::Map {
                    entries: left,
                    fallback: left_fallback,
                },
                Property::Map {
                    entries: right,
                    fallback: right_fallback,
                },
            ) => {
                left_fallback == right_fallback
                    && left.len() == right.len()
                    && left.iter().all(|(key, value)| {
                        right
                            .iter()
                            .any(|(other, other_value)| key == other && value == other_value)
                    })
            }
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
            Property::Map { entries, .. } => {
                f.debug_tuple("WidgetStateMapper").field(entries).finish()
            }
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
