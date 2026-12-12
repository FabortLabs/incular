//! Manually dispatched notifications from Flutter 3.50.0 notification_test.
//! These do not use a layout notifier, scroll event, or framework emission.

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    Builder, Notification, NotificationDispatcher, NotificationListener, SizedBox, Widget,
    internal::WidgetTree,
};
use std::{cell::RefCell, ptr, rc::Rc};

struct ManualNotification(u32);
impl Notification for ManualNotification {}

#[derive(Debug, Eq, PartialEq)]
struct Delivery {
    listener: &'static str,
    notification: *const ManualNotification,
    payload: u32,
}

type Log = Rc<RefCell<Vec<Delivery>>>;

struct Scene {
    _tree: WidgetTree,
    source: NotificationDispatcher,
    deliveries: Log,
}

impl Scene {
    fn mount(inner_stops: bool, outer_stops: bool) -> Self {
        let origin = Rc::new(RefCell::new(None));
        let descendant = Builder::new({
            let origin = origin.clone();
            move |context| {
                *origin.borrow_mut() = Some(NotificationDispatcher::of(context));
                SizedBox::shrink().into()
            }
        });
        let deliveries = Log::default();
        let listen = |child: Widget, listener: &'static str, stops: bool| -> Widget {
            let deliveries = deliveries.clone();
            NotificationListener::new(child)
                .on(move |event: &ManualNotification| {
                    deliveries.borrow_mut().push(Delivery {
                        listener,
                        notification: ptr::from_ref(event),
                        payload: event.0,
                    });
                    stops
                })
                .into()
        };
        let mut tree = WidgetTree::new();
        tree.mount(listen(
            listen(descendant.into(), "b", inner_stops),
            "a",
            outer_stops,
        ))
        .expect("mount nested listeners");
        tree.layout(Constraints::loose(Size::new(800., 600.)))
            .expect("build mounted descendant context");
        let source = origin
            .take()
            .expect("capture mounted descendant dispatcher");
        Self {
            _tree: tree,
            source,
            deliveries,
        }
    }

    fn assert_dispatch(&self, destinations: &[&'static str], consumed: bool) {
        assert!(self.deliveries.borrow().is_empty());
        let event = ManualNotification(17);
        assert_eq!(self.source.dispatch(&event), consumed);
        let expected: Vec<_> = destinations
            .iter()
            .map(|&listener| Delivery {
                listener,
                notification: ptr::from_ref(&event),
                payload: 17,
            })
            .collect();
        assert_eq!(*self.deliveries.borrow(), expected);
    }
}

/// notification_test.dart:15 "Notification basics - dispatch".
#[test]
fn notification_dispatch_visits_inner_then_outer_with_the_same_value() {
    Scene::mount(false, true).assert_dispatch(&["b", "a"], true);
}

/// notification_test.dart:43 "Notification basics - cancel".
#[test]
fn notification_dispatch_stops_when_the_inner_listener_consumes_it() {
    Scene::mount(true, true).assert_dispatch(&["b"], true);
}

/// notification_test.dart:11.
#[test]
fn custom_notification_has_the_default_single_line_description() {
    let event = ManualNotification(17);
    let label = event.diagnostic_description();
    assert_eq!(
        label,
        if cfg!(debug_assertions) {
            "ManualNotification()"
        } else {
            "Notification()"
        }
    );
    assert!(!label.is_empty() && !label.contains('\n') && label.trim() == label);
    assert!(!event.dispatch(None));
}

/// notification_test.dart:71. Despite its title, both callbacks return
/// false explicitly, and the outer listener still sees the same event.
#[test]
fn neither_listener_has_to_consume_the_event_for_it_to_bubble() {
    Scene::mount(false, false).assert_dispatch(&["b", "a"], false);
}

/// notification_test.dart:92. A standalone fixed metrics snapshot retains
/// even the out-of-range offset exactly when adapted to scroll activity.
#[test]
fn metrics_adaptation_keeps_the_exact_snapshot_including_out_of_range_pixels() {
    use incular_config::{Axis, AxisDirection};
    use incular_widgets::{ScrollMetrics, ScrollMetricsNotification, ScrollNotificationType};
    let metrics = ScrollMetrics {
        min_scroll_extent: 1.,
        max_scroll_extent: 2.,
        pixels: 3.,
        viewport_dimension: 4.,
        axis: Axis::Vertical,
        axis_direction: AxisDirection::Down,
        device_pixel_ratio: 5.,
        page_viewport_fraction: None,
    };
    let notification = ScrollMetricsNotification {
        metrics,
        depth: 0,
        context: None,
    };
    assert_eq!(notification.metrics.pixels, 3.);
    let update = notification.as_scroll_update();
    assert_eq!(update.kind, ScrollNotificationType::Update);
    assert_eq!(update.metrics, metrics);
    assert_eq!(update.metrics.pixels, 3.);
    assert_eq!(update.depth, 0);
    assert_eq!(update.drag_details, None);
}
