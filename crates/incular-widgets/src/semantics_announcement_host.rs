//! View-scoped delivery of framework accessibility announcements.

use std::{fmt, future::Future, pin::Pin, rc::Rc};

use incular_config::{Locale, LocaleResolver, LocalizationCatalog, TextDirection};
use incular_platform::SemanticsAnnouncement;

use crate::{BuildContext, View, ViewId, Widget};

type Delivery = Pin<Box<dyn Future<Output = Result<(), String>>>>;
type Send = dyn Fn(SemanticsAnnouncement) -> Delivery;
type Report = dyn Fn(SemanticsAnnouncementError);

#[derive(Clone)]
struct AnnouncementBindings {
    send: Rc<Send>,
    report: Option<Rc<Report>>,
    fallback_view: Option<ViewId>,
}

/// The host failed to deliver a view-targeted framework announcement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticsAnnouncementError {
    pub announcement: SemanticsAnnouncement,
    pub detail: String,
    pub library: &'static str,
    pub context: &'static str,
}

/// Installs an accessibility announcement transport for this subtree.
///
/// The embedder can route events to its accessibility bridge or to
/// `incular_platform::SemanticsService`. Announcing is opt-in and also
/// respects the current view's `MediaQuery.supportsAnnounce` capability.
pub struct SemanticsAnnouncementHost {
    bindings: AnnouncementBindings,
    child: Widget,
}

impl SemanticsAnnouncementHost {
    #[must_use]
    pub fn new<F, E>(
        send: impl Fn(SemanticsAnnouncement) -> F + 'static,
        child: impl Into<Widget>,
    ) -> Self
    where
        F: Future<Output = Result<(), E>> + 'static,
        E: fmt::Display,
    {
        Self {
            bindings: AnnouncementBindings {
                send: Rc::new(move |announcement| {
                    let delivery = send(announcement);
                    Box::pin(async move { delivery.await.map_err(|error| error.to_string()) })
                }),
                report: None,
                fallback_view: None,
            },
            child: child.into(),
        }
    }

    /// Reports transport failures without blocking or rolling back layout.
    #[must_use]
    pub fn on_error(mut self, report: impl Fn(SemanticsAnnouncementError) + 'static) -> Self {
        self.bindings.report = Some(Rc::new(report));
        self
    }

    /// Supplies the embedder's view ID when the subtree has no explicit
    /// `View` ancestor. An enclosing `View` always takes precedence.
    #[must_use]
    pub fn fallback_view(mut self, view: ViewId) -> Self {
        self.bindings.fallback_view = Some(view);
        self
    }
}

impl From<SemanticsAnnouncementHost> for Widget {
    fn from(value: SemanticsAnnouncementHost) -> Self {
        Widget::environment_scope(value.bindings, value.child)
    }
}

#[derive(Clone)]
pub(crate) struct AnnouncementTarget {
    bindings: AnnouncementBindings,
    view_id: i64,
}

impl AnnouncementTarget {
    pub(crate) fn for_context(context: &BuildContext<'_>) -> Option<Self> {
        if !context.supports_announce() {
            return None;
        }
        let bindings = context.depend_on::<AnnouncementBindings>()?;
        let view = View::maybe_of(context)
            .map(|data| data.id)
            .or(bindings.fallback_view)
            .unwrap_or(ViewId::PRIMARY);
        let view_id = i64::try_from(view.get()).ok()?;
        Some(Self { bindings, view_id })
    }

    pub(crate) fn announce(
        &self,
        message: String,
        direction: TextDirection,
        assertiveness: incular_platform::Assertiveness,
    ) {
        let announcement = SemanticsAnnouncement::new(self.view_id, message, direction)
            .assertiveness(assertiveness);
        let bindings = self.bindings.clone();
        // Dispatch after the build/validation so a host may schedule more
        // work without reentering the scoped widget or registry.
        use incular_animation::scheduler::{Priority, schedule_async_task};
        drop(schedule_async_task(
            move || async move {
                if let Err(detail) = (bindings.send)(announcement.clone()).await {
                    let report = SemanticsAnnouncementError {
                        announcement,
                        detail,
                        library: "widgets library",
                        context: "while sending semantics announcement",
                    };
                    if let Some(callback) = bindings.report {
                        callback(report);
                    } else {
                        tracing::warn!(detail = %report.detail, "{}", report.context);
                    }
                }
            },
            Priority::ANIMATION,
        ));
    }
}

pub(crate) fn announce_autocomplete_results(context: &BuildContext<'_>, available: bool) {
    let Some(target) = AnnouncementTarget::for_context(context) else {
        return;
    };
    let (key, fallback) = if available {
        (
            "widgets.autocomplete.search_results_found",
            "Search results found",
        )
    } else {
        ("widgets.autocomplete.no_results_found", "No results found")
    };
    let (message, direction) = context
        .depend_on::<(Locale, Rc<dyn LocalizationCatalog>)>()
        .and_then(|(locale, catalog)| {
            LocaleResolver::resolve_message(std::slice::from_ref(&locale), catalog.as_ref(), key)
                .map(|message| {
                    (
                        message.value.to_owned(),
                        LocaleResolver::text_direction(&locale),
                    )
                })
        })
        .unwrap_or_else(|| (fallback.to_owned(), TextDirection::Ltr));
    target.announce(message, direction, incular_platform::Assertiveness::Polite);
}
