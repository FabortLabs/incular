use super::*;
use incular_core::{ChangeNotifier, ChangeNotifierSubscription};
use incular_scroll::ScrollMetricsNotification;

/// Flutter's `NotificationListener`: listens for notifications bubbling up
/// the widget tree.
///
/// [`NotificationListener::on_notification`] receives scroll notifications
/// from descendant viewports. [`NotificationListener::on`] also accepts
/// typed notifications and [`LayoutChangedNotification`](crate::LayoutChangedNotification),
/// which receives both size changes and scrolling (but not metrics changes).
#[derive(Clone, TypedBuilder)]
pub struct NotificationListener {
    #[builder(default)]
    callback: Option<Rc<dyn Fn(ScrollNotification) -> bool>>,
    #[builder(default, setter(skip))]
    handlers: Vec<crate::notification::NotificationHandler>,
    #[builder(setter(into))]
    child: Widget,
}

impl NotificationListener {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            callback: None,
            handlers: Vec::new(),
            child: child.into(),
        }
    }

    /// Flutter `NotificationListener<T>.onNotification` for notifications
    /// of type `T`. Returning `true` stops the notification from reaching an
    /// outer listener.
    #[must_use]
    pub fn on<T: std::any::Any>(mut self, callback: impl Fn(&T) -> bool + 'static) -> Self {
        self.handlers
            .push(crate::notification::NotificationHandler::new(callback));
        self
    }

    /// Receives scroll notifications from descendant viewports. Returning
    /// `true` stops the notification from reaching an outer listener. This
    /// normalized stream includes geometry changes as `Metrics`; use
    /// [`Self::on`] for separate typed metrics and activity notifications.
    #[must_use]
    pub fn on_notification(
        mut self,
        callback: impl Fn(ScrollNotification) -> bool + 'static,
    ) -> Self {
        self.callback = Some(Rc::new(callback));
        self
    }
}

impl From<NotificationListener> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: NotificationListener) -> Self {
        use crate::LayoutChangedNotification;

        let scroll_handlers: Vec<_> = value
            .handlers
            .iter()
            .filter(|handler| {
                handler.handles::<ScrollNotification>()
                    || handler.handles::<ScrollMetricsNotification>()
                    || handler.handles::<LayoutChangedNotification>()
            })
            .cloned()
            .collect();
        let mut callback = value.callback;
        if !scroll_handlers.is_empty() {
            let direct = callback.take();
            callback = Some(Rc::new(move |scroll| {
                if direct.as_ref().is_some_and(|direct| direct(scroll)) {
                    return true;
                }
                if scroll.kind == ScrollNotificationType::Metrics {
                    let metrics = ScrollMetricsNotification {
                        metrics: scroll.metrics,
                        depth: scroll.depth,
                        context: scroll.context,
                    };
                    return scroll_handlers
                        .iter()
                        .any(|handler| handler.notify(&metrics, None));
                }
                let layout_change = LayoutChangedNotification::for_notification(&scroll);
                scroll_handlers
                    .iter()
                    .any(|handler| handler.notify(&scroll, layout_change.as_ref()))
            }));
        }
        let child = Widget::notification_listener(callback, value.child);
        if value.handlers.is_empty() {
            child
        } else {
            crate::notification::listen(value.handlers, child)
        }
    }
}

/// Observes scroll notifications.
#[derive(Clone, TypedBuilder)]
pub struct ScrollNotificationObserver {
    #[builder(setter(into))]
    child: Widget,
}

impl ScrollNotificationObserver {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
        }
    }

    /// The nearest mounted observer, tracked as an inherited dependency.
    #[must_use]
    pub fn maybe_of(
        context: &crate::BuildContext<'_>,
    ) -> Option<Rc<ScrollNotificationObserverState>> {
        context.depend_on_shared::<ScrollNotificationObserverState>()
    }

    /// The nearest mounted observer. Panics when no observer encloses the context.
    #[must_use]
    pub fn of(context: &crate::BuildContext<'_>) -> Rc<ScrollNotificationObserverState> {
        Self::maybe_of(context)
            .expect("ScrollNotificationObserver::of requires an ancestor observer")
    }
}

impl From<ScrollNotificationObserver> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ScrollNotificationObserver) -> Self {
        Widget::retained_builder(
            |_| RetainedScrollObserver::default(),
            move |state, _, _| {
                let observer = state.0.clone();
                let child = Widget::shared_environment_scope(observer.clone(), value.child.clone());
                NotificationListener::new(child)
                    .on_notification(move |notification| {
                        observer.dispatch(notification);
                        false
                    })
                    .into()
            },
            false,
        )
    }
}

/// Listener state for a mounted [`ScrollNotificationObserver`].
#[derive(Default)]
pub struct ScrollNotificationObserverState {
    listeners: ChangeNotifier,
    current: Cell<Option<ScrollNotification>>,
}

impl ScrollNotificationObserverState {
    /// Registers an ordered callback. Drop the returned subscription to remove
    /// only that registration. Observer callbacks never stop bubbling.
    pub fn add_listener(
        self: &Rc<Self>,
        callback: impl Fn(ScrollNotification) + 'static,
    ) -> ChangeNotifierSubscription {
        let observer = Rc::downgrade(self);
        self.listeners.add_listener(move || {
            if let Some(notification) = observer.upgrade().and_then(|state| state.current.get()) {
                callback(notification);
            }
        })
    }

    fn dispatch(&self, notification: ScrollNotification) {
        let notification = if notification.kind == ScrollNotificationType::Metrics {
            // Flutter's ScrollMetricsNotification.asScrollUpdate gives an
            // observer a geometry snapshot even when no scrolling occurred.
            ScrollMetricsNotification {
                metrics: notification.metrics,
                depth: notification.depth,
                context: notification.context,
            }
            .as_scroll_update()
        } else {
            notification
        };
        let previous = self.current.replace(Some(notification));
        let _reset = ObserverDelivery {
            current: &self.current,
            previous,
        };
        self.listeners.notify_listeners();
    }
}

struct ObserverDelivery<'a> {
    current: &'a Cell<Option<ScrollNotification>>,
    previous: Option<ScrollNotification>,
}

impl Drop for ObserverDelivery<'_> {
    fn drop(&mut self) {
        self.current.set(self.previous);
    }
}

#[derive(Default)]
struct RetainedScrollObserver(Rc<ScrollNotificationObserverState>);

impl crate::tree::RetainedState for RetainedScrollObserver {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        self.0.listeners.dispose();
    }

    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}
