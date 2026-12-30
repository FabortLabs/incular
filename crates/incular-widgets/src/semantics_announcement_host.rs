//! View-scoped delivery of framework accessibility announcements.

use std::{fmt, future::Future, pin::Pin, rc::Rc};

use incular_config::{Locale, LocaleResolver, LocalizationCatalog, TextDirection};
use incular_platform::{Assertiveness, SemanticsAnnouncement, SemanticsEvent};

use crate::{BuildContext, View, ViewId, Widget, tree::SemanticEventSink};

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

/// Replaces the way announcements of this subtree reach the screen reader,
/// for a host of its own or to record them. Without one they go to the
/// window's host.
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
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: SemanticsAnnouncementHost) -> Self {
        Widget::environment_scope(value.bindings, value.child)
    }
}

/// Makes a screen reader say something the user cannot find on the screen,
/// Flutter's `SemanticsService.sendAnnouncement`.
///
/// Prefer a live region ([`Semantics::live_region`](crate::Semantics)) for
/// text that is visible. Android discourages announcements for that reason;
/// [`BuildContext::supports_announce`] is false there, and the widgets of the
/// framework stay silent.
#[derive(Clone)]
pub struct SemanticsAnnouncer {
    transport: Transport,
    view_id: i64,
}

#[derive(Clone)]
enum Transport {
    Installed(AnnouncementBindings),
    Window(SemanticEventSink),
}

impl SemanticsAnnouncer {
    /// The announcer of the view around `context`. It is silent while no
    /// host listens.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> Self {
        let bindings = context.depend_on::<AnnouncementBindings>();
        let view = View::maybe_of(context)
            .map(|data| data.id)
            .or(bindings
                .as_ref()
                .and_then(|bindings| bindings.fallback_view))
            .unwrap_or(ViewId::PRIMARY);
        let transport = match bindings {
            Some(bindings) => Transport::Installed(bindings),
            None => Transport::Window(context.depend_on::<SemanticEventSink>().unwrap_or_default()),
        };
        Self {
            transport,
            // Flutter's view IDs are signed.
            view_id: view.get().cast_signed(),
        }
    }

    /// For widgets that announce without being asked to.
    pub(crate) fn if_supported(context: &BuildContext<'_>) -> Option<Self> {
        context.supports_announce().then(|| Self::of(context))
    }

    /// Announces `message`. [`Assertiveness::Assertive`] interrupts what is
    /// being said.
    pub fn announce(
        &self,
        message: impl Into<String>,
        direction: TextDirection,
        assertiveness: Assertiveness,
    ) {
        let announcement = SemanticsAnnouncement::new(self.view_id, message, direction)
            .assertiveness(assertiveness);
        let transport = self.transport.clone();
        // Dispatch after the build/validation so a host may schedule more
        // work without reentering the scoped widget or registry.
        use incular_animation::scheduler::{Priority, schedule_async_task};
        drop(schedule_async_task(
            move || async move {
                let bindings = match transport {
                    Transport::Installed(bindings) => bindings,
                    Transport::Window(sink) => {
                        sink.emit(None, SemanticsEvent::Announce(announcement));
                        return;
                    }
                };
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
    let Some(target) = SemanticsAnnouncer::if_supported(context) else {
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
    target.announce(message, direction, Assertiveness::Polite);
}
