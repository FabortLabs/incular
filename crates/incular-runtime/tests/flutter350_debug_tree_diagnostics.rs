#![cfg(feature = "devtools")]

use std::time::Instant;

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_devtools_protocol::{DevWindowId, ErrorCode, TreeDelta};
use incular_platform::{PhysicalSize, PlatformEvent, WindowEvent, WindowMetrics};
use incular_runtime::Application;
use incular_widgets::{Padding, Widget};

#[test]
fn mounted_debug_queries_share_live_geometry_without_scheduling_work() {
    let mut app = Application::new(|_| {
        Padding::all(10., Widget::box_(Size::new(30., 20.), Color::WHITE)).into()
    })
    .unwrap();
    let window = app.primary_window();
    let id = DevWindowId::new(
        u64::from(window.index()) + 1,
        u64::from(window.generation()),
    );
    let physical = PhysicalSize::new(2400, 1800);
    let logical = Size::new(800., 600.);
    app.handle_window_event(WindowEvent::platform(
        window,
        PlatformEvent::Metrics(WindowMetrics::new(physical, 3.)),
    ));
    app.run_window_frame_at(window, Constraints::tight(logical), Instant::now())
        .unwrap()
        .expect("initial scene");
    assert!(!app.frame_requested(window));

    let metrics = app.window_diagnostics(window).unwrap();
    assert_eq!(
        (
            metrics.physical_size,
            metrics.logical_size,
            metrics.scale_factor
        ),
        (physical, logical, 3.)
    );
    let bounds = app.devtools_window_layout_bounds(window, 8);
    assert!(bounds.contains(&[0., 0., 800., 600.]), "{bounds:?}");
    assert!(bounds.contains(&[10., 10., 780., 580.]), "{bounds:?}");

    let widget_tree = app.devtools_widget_tree(id).unwrap();
    let [
        TreeDelta::Snapshot {
            root,
            nodes,
            truncated,
            ..
        },
    ] = widget_tree.as_slice()
    else {
        panic!("expected one complete mounted widget snapshot");
    };
    assert!(!truncated);
    assert_eq!(root.parent, None);
    let padding = std::iter::once(root.as_ref())
        .chain(nodes)
        .find(|node| node.type_name == "Padding")
        .unwrap_or_else(|| panic!("expected the mounted padding in {widget_tree:?}"));
    assert_eq!(padding.child_ids.len(), 1);
    assert!(
        nodes
            .iter()
            .any(|node| node.id == padding.child_ids[0] && node.parent == Some(padding.id))
    );

    let (layers, truncated) = app.devtools_layer_tree(id).unwrap();
    assert!(!truncated);
    let root_layer = layers.first().expect("retained layer root");
    assert_eq!(root_layer.parent, None);
    assert!(
        layers.iter().any(|layer| {
            layer.kind == "Picture" && layer.bounds == Some([10., 10., 780., 580.])
        }),
        "{layers:?}"
    );
    for layer in &layers[1..] {
        let parent = layer.parent.expect("non-root layers have a parent");
        assert!(
            layers
                .iter()
                .any(|entry| entry.id == parent && entry.children.contains(&layer.id))
        );
    }
    assert_eq!(app.devtools_widget_tree(id).unwrap(), widget_tree);
    assert_eq!(app.devtools_layer_tree(id).unwrap(), (layers, false));
    let mut roots = incular_widgets::FlutterInspectorProjectRoots::default();
    roots.reset();
    assert!(
        app.devtools_inspector_summary_children(id, padding.id, &roots)
            .unwrap()
            .is_empty()
    );
    for invalid in [
        DevWindowId::new(0, id.generation()),
        DevWindowId::new(u64::MAX, id.generation()),
        DevWindowId::new(id.index(), u64::MAX),
    ] {
        assert_eq!(app.devtools_widget_tree(invalid), Err(ErrorCode::StaleId));
        assert_eq!(app.devtools_layer_tree(invalid), Err(ErrorCode::StaleId));
        assert_eq!(
            app.devtools_semantics_tree(invalid),
            Err(ErrorCode::StaleId)
        );
        assert_eq!(
            app.devtools_runtime_diagnostics(invalid),
            Err(ErrorCode::StaleId)
        );
        assert_eq!(
            app.devtools_work_counts(invalid, 8),
            Err(ErrorCode::StaleId)
        );
        assert_eq!(
            app.devtools_inspector_children(invalid, padding.id),
            Err(ErrorCode::StaleId)
        );
        assert_eq!(
            app.devtools_inspector_summary_children(invalid, padding.id, &roots),
            Err(ErrorCode::StaleId)
        );
    }
    assert!(!app.frame_requested(window));
    assert_eq!(
        app.window_diagnostics(window).unwrap().requested_frames,
        metrics.requested_frames
    );

    assert!(app.close_window(window));
    assert!(app.active_window_ids().is_empty());
    assert_eq!(app.debug_dump(), "Application");
    assert_eq!(app.devtools_widget_tree(id), Err(ErrorCode::StaleId));
    assert_eq!(app.devtools_layer_tree(id), Err(ErrorCode::StaleId));
}
