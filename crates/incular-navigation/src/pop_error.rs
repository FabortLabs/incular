use std::{
    any::{Any, TypeId, type_name},
    fmt,
};

use incular_core::{DiagnosticLevel, ErrorDiagnostic, FlutterError};

use crate::Route;

/// A typed pop that did not consume its argument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavigatorPopResultError<T> {
    /// The active route expected a different concrete result type.
    TypeMismatch { value: T, diagnostic: FlutterError },
    /// There was no pop: the route was absent, blocked, or handled it locally.
    NotPopped(T),
}

impl<T> NavigatorPopResultError<T> {
    /// Returns the value unchanged, including when a guard vetoed the pop.
    pub fn into_value(self) -> T {
        match self {
            Self::TypeMismatch { value, .. } | Self::NotPopped(value) => value,
        }
    }

    /// The framework's type-check diagnostic, if that was what prevented the pop.
    #[must_use]
    pub fn diagnostic(&self) -> Option<&FlutterError> {
        match self {
            Self::TypeMismatch { diagnostic, .. } => Some(diagnostic),
            Self::NotPopped(_) => None,
        }
    }
}

impl<T> fmt::Display for NavigatorPopResultError<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(diagnostic) = self.diagnostic() {
            diagnostic.fmt(formatter)
        } else {
            formatter.write_str("Navigator did not pop the route")
        }
    }
}

impl<T: fmt::Debug> std::error::Error for NavigatorPopResultError<T> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.diagnostic()
            .map(|diagnostic| diagnostic as &dyn std::error::Error)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct RouteResultType {
    pub id: TypeId,
    pub name: &'static str,
}

impl RouteResultType {
    pub fn of<T: 'static>() -> Self {
        let id = TypeId::of::<T>();
        let name = if id == TypeId::of::<String>() {
            "String"
        } else {
            type_name::<T>()
        };
        Self { id, name }
    }
}

pub(crate) fn diagnose_type_mismatch<T: fmt::Debug + 'static>(
    method: &str,
    route: &Route,
    expected: RouteResultType,
    value: &T,
) -> FlutterError {
    let provided = RouteResultType::of::<T>();
    let erased = value as &dyn Any;
    let value = erased
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| erased.downcast_ref::<&'static str>().copied())
        .map_or_else(|| format!("{value:?}"), str::to_owned);
    let kind = route.diagnostic_kind;
    let name = route.settings.name_option().unwrap_or("none");
    let arguments = route.settings.raw_arguments();
    let animation = route
        .transition
        .route_animation()
        .map(|animation| format!(", animation: {}", animation.animation()))
        .unwrap_or_default();

    FlutterError::try_from_parts([
        ErrorDiagnostic::new(
            format!(
                "A request was made to pop a route with a result of type {}, but the route expected a value of type {}.",
                provided.name, expected.name,
            ),
            DiagnosticLevel::Summary,
        ),
        ErrorDiagnostic::new(
            format!(
                "This usually happens when the type provided to Navigator.{method}() is not a subtype of the type expected by the Route (e.g. DialogRoute<Null>), or when a generic type is explicitly provided to a route creation method (such as showRawDialog<T>()) but the popped value does not match this type.",
            ),
            DiagnosticLevel::Info,
        ),
        ErrorDiagnostic::new(
            format!("The route was: {kind}<{}>(RouteSettings({name}, {arguments}){animation})", expected.name),
            DiagnosticLevel::Info,
        ),
        ErrorDiagnostic::new(
            format!("The provided result was: {value}"),
            DiagnosticLevel::Info,
        ),
    ]).expect("one leading summary")
}
