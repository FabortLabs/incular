//! A platform accessibility service and AccessKit are independent
//! consumers of one window's retained semantics.

use incular_accessibility::MobileAccessibilityProjection;
use incular_config::Constraints;
use incular_core::{Size, time::Instant};
use incular_runtime::Application;
use incular_widgets::{Semantics, SizedBox};

#[test]
fn platform_service_keeps_publishing_after_accesskit_deactivates() {
    let mut application =
        Application::new(|_| Semantics::new(SizedBox::expand()).label("shared").into())
            .unwrap();
    let window = application.primary_window();
    let bounds = Constraints::tight(Size::new(400., 300.));
    // An AccessKit consumer has already collected the tree and is idle.
    application.set_semantics_enabled(window, true);
    application
        .run_window_frame_at(window, bounds, Instant::now())
        .unwrap();
    assert!(!application.frame_requested(window));

    // A platform service (such as a browser page) holds its own demand.
    let mut projection = MobileAccessibilityProjection::default();
    let demand = application.ensure_semantics(window).unwrap();
    projection.activate();
    // The initial service redraw can consume the already retained tree.
    let first = application
        .sync_semantics_projection(window, &mut projection)
        .unwrap();
    let [node] = first.nodes.as_slice() else {
        panic!("expected the live window label");
    };
    assert_eq!(node.semantic.label.as_deref(), Some("shared"));
    application.set_semantics_enabled(window, false);
    assert_eq!(application.semantics_enabled(window), Some(true));
    assert!(!application.frame_requested(window));
    assert!(
        application
            .sync_semantics_projection(window, &mut projection)
            .is_none(),
        "AccessKit deactivation must neither remove nor republish service nodes"
    );
    drop(demand);
    assert_eq!(application.semantics_enabled(window), Some(false));
    assert!(application.frame_requested(window));
}
