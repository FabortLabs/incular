//! The native AccessKit adapter rejected the update of an application whose
//! semantic content sat under a layout-only widget: the projection published
//! every node but attached only the first root to the window. The real
//! `accesskit_consumer` tree validates each update here, as the adapter does.

use accesskit_consumer::{Node, Tree, TreeChangeHandler};
use incular_accessibility::AccessKitProjection;
use incular_config::Constraints;
use incular_core::Size;
use incular_semantics::Role as SemanticRole;
use incular_widgets::{
    Column, Text, TextDirection, Widget,
    internal::{ExplicitSemantics, WidgetTree},
};

struct Ignore;

impl TreeChangeHandler for Ignore {
    fn node_added(&mut self, _: &Node) {}
    fn node_updated(&mut self, _: &Node, _: &Node) {}
    fn focus_moved(&mut self, _: Option<&Node>, _: Option<&Node>) {}
    fn node_removed(&mut self, _: &Node) {}
}

fn content(labels: &[(u64, &str)]) -> Widget {
    Widget::from(Column::new(
        labels
            .iter()
            .map(|&(key, label)| {
                Widget::from(Text::new(label).text_direction(TextDirection::Ltr))
                    .with_key(key)
                    .semantics(ExplicitSemantics::new(SemanticRole::Group).label(label.to_owned()))
            })
            .collect::<Vec<_>>(),
    ))
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(200.0, 120.0)))
        .expect("layout");
    tree.update_semantics();
}

fn window_children(tree: &Tree) -> Vec<String> {
    tree.state()
        .root()
        .children()
        .filter_map(|node| node.label())
        .collect()
}

#[test]
fn layout_only_root_content_reaches_the_native_tree() {
    let mut widgets = WidgetTree::new();
    let root = widgets
        .mount(content(&[(1, "play"), (2, "pause"), (3, "stop")]))
        .expect("mount");
    frame(&mut widgets);
    assert_eq!(widgets.semantics().roots().len(), 3);

    let mut projection = AccessKitProjection::new();
    projection.activate();
    let initial = projection
        .sync(widgets.semantics(), 1.0)
        .expect("initial tree")
        .into_accesskit();
    let mut native = Tree::new(initial, true);
    assert_eq!(window_children(&native), ["play", "pause", "stop"]);

    // Adding, dropping and reordering top-level content stays valid.
    widgets
        .update(root, content(&[(3, "stop"), (4, "seek"), (1, "play")]))
        .unwrap();
    frame(&mut widgets);
    let next = projection
        .sync(widgets.semantics(), 1.0)
        .expect("root change")
        .into_accesskit();
    native.update_and_process_changes(next, &mut Ignore);
    assert_eq!(window_children(&native), ["stop", "seek", "play"]);
}

#[test]
fn a_zero_surface_leaves_only_the_native_accessibility_root() {
    use incular_accessibility::MobileAccessibilityProjection;
    use incular_core::time::Instant;
    use incular_platform::{PhysicalSize, PlatformEvent, WindowEvent, WindowMetrics};
    use incular_runtime::Application;
    use incular_widgets::Semantics;

    let mut app = Application::new(|_| Semantics::builder().build().selected(true).into()).unwrap();
    let window = app.primary_window();
    app.set_semantics_enabled(window, true);
    let mut projection = AccessKitProjection::new();
    projection.activate();
    let mut mobile = MobileAccessibilityProjection::new();
    mobile.activate();
    let frame = |app: &mut Application, logical: Size| {
        app.handle_window_event(WindowEvent::platform(
            window,
            PlatformEvent::Metrics(WindowMetrics::new(
                PhysicalSize::new((logical.width * 3.) as u32, (logical.height * 3.) as u32),
                3.,
            )),
        ));
        app.run_window_frame_at(window, Constraints::tight(logical), Instant::now())
            .unwrap();
    };
    let initial = Size::new(800., 600.);
    frame(&mut app, initial);
    let full_tree = app
        .sync_accessibility(window, &mut projection)
        .unwrap()
        .into_accesskit();
    assert_eq!(full_tree.tree.as_ref().unwrap().root.0, 0);
    let mut native = Tree::new(full_tree, true);
    let root = native.state().root().id();
    let initial_bounds = native.state().root().raw_bounds().unwrap();
    assert_eq!(
        (
            initial_bounds.x0,
            initial_bounds.y0,
            initial_bounds.x1,
            initial_bounds.y1
        ),
        (0., 0., 2400., 1800.)
    );
    let first_mobile = app.sync_semantics_projection(window, &mut mobile).unwrap();
    assert_eq!(first_mobile.nodes.len(), 1);
    let child_mobile = first_mobile.nodes[0].native_id;
    let children = native.state().root().children().collect::<Vec<_>>();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].is_selected(), Some(true));
    let child = children[0].id();

    frame(&mut app, Size::ZERO);
    let empty = app
        .sync_accessibility(window, &mut projection)
        .unwrap()
        .into_accesskit();
    native.update_and_process_changes(empty, &mut Ignore);
    assert_eq!(native.state().root().id(), root);
    assert_eq!(native.state().root().children().count(), 0);
    assert!(native.state().node_by_id(child).is_none());
    let empty_bounds = native.state().root().raw_bounds().unwrap();
    assert_eq!(
        (
            empty_bounds.x0,
            empty_bounds.y0,
            empty_bounds.x1,
            empty_bounds.y1
        ),
        (0., 0., 0., 0.)
    );
    assert!(
        app.sync_accessibility(window, &mut projection).is_none(),
        "no duplicate update when still collapsed"
    );
    let empty_mobile = app.sync_semantics_projection(window, &mut mobile).unwrap();
    assert!(empty_mobile.nodes.is_empty() && empty_mobile.roots.is_empty());
    assert_eq!(empty_mobile.removed, [child_mobile]);
    assert!(app.sync_semantics_projection(window, &mut mobile).is_none());

    frame(&mut app, initial);
    let restored = app
        .sync_accessibility(window, &mut projection)
        .unwrap()
        .into_accesskit();
    native.update_and_process_changes(restored, &mut Ignore);
    assert_eq!(native.state().root().id(), root);
    assert_eq!(native.state().root().children().count(), 1);
    let restored_mobile = app.sync_semantics_projection(window, &mut mobile).unwrap();
    assert_eq!(restored_mobile.nodes.len(), 1);
    assert_eq!(
        restored_mobile.nodes[0].semantic.id,
        first_mobile.nodes[0].semantic.id
    );
}
