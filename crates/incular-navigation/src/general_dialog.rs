use std::{error::Error, fmt, rc::Rc, time::Duration};

use incular_core::{Color, Offset};
use incular_widgets::{
    BuildContext, DisplayFeatureSubScreen, DoubleAnimation, FadeTransition, Semantics, Widget,
};

use crate::{
    ModalBarrier, Navigator, PageRouteBuilder, PageTransitionBuilder, PendingRoute,
    RoutePresentation, RouteSettings,
};

/// A neutral dialog route with the defaults of Flutter's `showGeneralDialog`.
/// Its content and transition need no design-system widgets. Without an
/// explicit anchor, the dialog uses the mounted Directionality to select
/// the start-most sub-screen of its view.
#[must_use]
#[derive(Clone)]
pub struct GeneralDialog {
    child: Widget,
    anchor_point: Option<Offset>,
    barrier: ModalBarrier,
    duration: Duration,
    transition: Option<PageTransitionBuilder>,
    barrier_builder: Option<RouteBarrierBuilder>,
    root_navigator: bool,
    request_focus: Option<bool>,
    settings: Option<RouteSettings>,
}

impl GeneralDialog {
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            anchor_point: None,
            barrier: ModalBarrier {
                dismissible: false,
                color: Color::from_argb32(0x80000000),
                label: None,
            },
            duration: Duration::from_millis(200),
            transition: None,
            barrier_builder: None,
            root_navigator: true,
            request_focus: None,
            settings: None,
        }
    }

    /// Places dialog content in the sub-screen closest to this view-local point.
    /// The barrier can still cover the whole navigator.
    pub fn anchor_point(mut self, anchor: Offset) -> Self {
        self.anchor_point = Some(anchor);
        self
    }

    pub fn barrier_dismissible(mut self, dismissible: bool) -> Self {
        self.barrier.dismissible = dismissible;
        self
    }

    pub fn barrier_color(mut self, color: Color) -> Self {
        self.barrier.color = color;
        self
    }

    pub fn barrier_label(mut self, label: impl Into<String>) -> Self {
        self.barrier.label = Some(label.into());
        self
    }

    /// Wraps or replaces the default barrier in its own mounted context.
    /// Keep the supplied barrier as a descendant to preserve its input
    /// handling, painting and accessibility behavior.
    pub fn barrier_builder(
        mut self,
        builder: impl for<'a> Fn(&BuildContext<'a>, RouteBarrierDetails, Widget) -> Widget + 'static,
    ) -> Self {
        self.barrier_builder = Some(Rc::new(builder));
        self
    }

    /// Overrides the duration in both directions.
    pub fn transition_duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    /// Replaces the default linear fade on the dialog's content.
    pub fn transition_builder(
        mut self,
        builder: impl Fn(&DoubleAnimation, &DoubleAnimation, Widget) -> Widget + 'static,
    ) -> Self {
        self.transition = Some(Rc::new(builder));
        self
    }

    /// Selects the outermost (default) or nearest mounted navigator.
    pub fn use_root_navigator(mut self, use_root: bool) -> Self {
        self.root_navigator = use_root;
        self
    }

    /// Overrides the selected navigator's automatic focus preference.
    pub fn request_focus(mut self, request: bool) -> Self {
        self.request_focus = Some(request);
        self
    }

    pub fn settings(mut self, settings: RouteSettings) -> Self {
        self.settings = Some(settings);
        self
    }

    /// Pushes the dialog and returns its typed result handle.
    pub fn show<T: 'static>(
        self,
        context: &BuildContext<'_>,
    ) -> Result<PendingRoute<T>, GeneralDialogError> {
        if self.barrier.dismissible && self.barrier.label.is_none() {
            return Err(GeneralDialogError::MissingBarrierLabel);
        }
        let navigator = if self.root_navigator {
            Navigator::maybe_root_of(context)
        } else {
            Navigator::maybe_of(context)
        }
        .ok_or(GeneralDialogError::MissingNavigator)?;
        let transition = self.transition;
        let screen = DisplayFeatureSubScreen::new(self.child);
        let screen = match self.anchor_point {
            Some(anchor) => screen.anchor_point(anchor),
            None => screen,
        };
        let content = Semantics::new(screen)
            .scopes_route(true)
            .explicit_child_nodes(true);
        let mut builder = PageRouteBuilder::new("", content)
            .presentation(RoutePresentation::modal(self.barrier))
            .transition_duration(self.duration)
            .reverse_transition_duration(self.duration)
            .transitions_builder(move |animation, secondary, child| match &transition {
                Some(builder) => builder(animation, secondary, child),
                None => FadeTransition::from_animation(animation.clone(), child),
            });
        if let Some(settings) = self.settings {
            builder = builder.settings(settings);
        }
        if let Some(request) = self.request_focus {
            builder = builder.request_focus(request);
        }
        let mut route = builder.build();
        route.general_dialog = true;
        route.barrier_builder = self.barrier_builder;
        Ok(navigator.push_with_result(route))
    }
}

/// The animation and configuration supplied to a dialog's barrier builder.
#[derive(Clone)]
pub struct RouteBarrierDetails {
    pub animation: DoubleAnimation,
    pub barrier_color: Option<Color>,
    pub barrier_label: Option<String>,
    pub barrier_dismissible: bool,
}

/// Builds the replacement or wrapper for a dialog's default barrier.
pub type RouteBarrierBuilder =
    Rc<dyn for<'a> Fn(&BuildContext<'a>, RouteBarrierDetails, Widget) -> Widget>;

/// Reasons a neutral dialog could not be shown.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GeneralDialogError {
    MissingBarrierLabel,
    MissingNavigator,
}

impl fmt::Display for GeneralDialogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MissingBarrierLabel => "a dismissible dialog needs a barrier label",
            Self::MissingNavigator => "the dialog context does not include a mounted navigator",
        })
    }
}

impl Error for GeneralDialogError {}
