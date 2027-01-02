//! A navigator as a widget, which the runtime around it presents.

use crate::{HeroControllerScope, Navigator};
use incular_widgets::{Builder, Widget};
use std::rc::Rc;

/// What presents the navigators in a tree. The runtime installs one as a
/// service of its tree, because transitions, focus and Back need its frames.
#[doc(hidden)]
#[derive(Clone)]
pub struct NavigatorHost(Rc<Present>);

type Present = dyn Fn(&Navigator, bool) -> Widget;

impl NavigatorHost {
    /// `present` also takes whether the navigator is in a page of another.
    #[must_use]
    pub fn new(present: impl Fn(&Navigator, bool) -> Widget + 'static) -> Self {
        Self(Rc::new(present))
    }
}

/// Shows the navigator's routes: its pages with their transitions and heroes,
/// its dialogs over them, and for a while the ones that leave. Put a navigator
/// in the tree once.
///
/// ```no_run
/// use incular_navigation::{Navigator, Page};
/// use incular_widgets::{Text, Widget};
///
/// let navigator = Navigator::new();
/// navigator.push_page(Page::new("/", Text::new("Home")));
/// let pages: Widget = navigator.into();
/// ```
impl From<Navigator> for Widget {
    fn from(navigator: Navigator) -> Self {
        Builder::new(move |context| {
            if let Some(host) = context.find_shared::<NavigatorHost>() {
                if HeroControllerScope::maybe_of(context).is_some() {
                    // Before the routes mount, so that they mount only once.
                    for route in navigator.routes() {
                        route.heroes().activate();
                    }
                }
                let is_nested = Navigator::maybe_of(context).is_some();
                return (host.0)(&navigator, is_nested);
            }
            // A tree without a runtime has no frames to animate in.
            navigator.current().map_or_else(
                || incular_widgets::SizedBox::shrink().into(),
                |route| route.presented_child(),
            )
        })
        .into()
    }
}
