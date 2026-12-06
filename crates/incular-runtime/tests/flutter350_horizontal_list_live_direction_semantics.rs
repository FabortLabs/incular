//! A mounted ListView's semantics arrow and paint follow ambient direction.
#[path = "../../incular-widgets/tests/common/visible.rs"]
mod visible;

use accesskit::{Action, ActionRequest, NodeId, TreeId};
use incular_accessibility::AccessKitProjection;
use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_semantics::{Role, SemanticAction, SemanticActionKind};
use incular_widgets::{Center, Directionality, ListView, SizedBox, Widget};
use std::time::Duration;

fn color(i: u64) -> Color {
    Color::rgba(i as u8, 181, 225, 255)
}

#[test]
fn a_retained_horizontal_list_flips_its_trailing_edge_semantic_action() {
    let scroll = ScrollController::new();
    let build = |direction| {
        let rows = (0..6).map(|i| Widget::box_(Size::new(290., 50.), color(i)).with_key(i));
        let list = ListView::new(rows)
            .item_extent(290.)
            .scroll_direction(Axis::Horizontal)
            .controller(scroll.clone());
        Directionality::new(
            direction,
            Center::new(
                SizedBox::new()
                    .height(50.)
                    .child(Widget::from(list).with_key("live list")),
            ),
        )
        .into()
    };
    let mut runtime = Runtime::new(build(TextDirection::Ltr)).unwrap();
    let viewport = Constraints::tight(Size::new(800., 600.));
    let t = Instant::now();
    runtime.run_frame_at(viewport, t).unwrap();
    let list = runtime
        .tree()
        .element_with_key(&"live list".into())
        .unwrap();
    let lease = scroll.attachment_id().unwrap();
    assert_eq!(scroll.max_offset(), 940.);
    assert!(scroll.jump_to(940.));

    let bounds = |runtime: &Runtime, expected: [f32; 3]| {
        let tree = runtime.tree();
        for (i, left) in (3..6_u64).zip(expected) {
            let element = tree.element_with_key(&i.into()).unwrap();
            assert_eq!(
                tree.element_bounds(element),
                Some(Rect::from_origin_size(
                    Offset::new(left, 275.),
                    Size::new(290., 50.)
                ))
            );
        }
    };
    let painted = |runtime: &mut Runtime, t| {
        let (paint, _) = runtime.run_frame_at(viewport, t).unwrap();
        let mut rows: Vec<_> = visible::visible(&paint)
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { color: rgba, .. } => (0..6).find(|&i| color(i) == *rgba),
                _ => None,
            })
            .collect();
        rows.sort_unstable();
        assert_eq!(rows, [3, 4, 5]);
    };
    painted(&mut runtime, t + Duration::from_millis(16));
    bounds(&runtime, [-70., 220., 510.]);

    let (id, node) = runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.role == Role::ScrollView)
        .unwrap();
    assert!(node.actions.contains(&SemanticActionKind::ScrollRight));
    assert!(!node.actions.contains(&SemanticActionKind::ScrollLeft));
    let mut projection = AccessKitProjection::new();
    projection.activate();
    projection.sync(runtime.tree().semantics(), 1.).unwrap();
    let native = NodeId(projection.native_node_id(id).unwrap());
    let request = |action| ActionRequest {
        action,
        target_node: native,
        target_tree: TreeId::ROOT,
        data: None,
    };
    let old = projection
        .translate_action(&request(Action::ScrollLeft))
        .unwrap();
    assert_eq!(old.node, id);
    assert_eq!(old.action, SemanticAction::ScrollRight);
    assert!(
        projection
            .translate_action(&request(Action::ScrollRight))
            .is_none()
    );

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, build(TextDirection::Rtl))
        .unwrap();
    painted(&mut runtime, t + Duration::from_millis(32));
    bounds(&runtime, [580., 290., 0.]);
    assert_eq!(
        runtime.tree().element_with_key(&"live list".into()),
        Some(list)
    );
    assert_eq!(scroll.attachment_id(), Some(lease));
    assert_eq!(scroll.offset(), 940.);
    let node = runtime.tree().semantics().node(id).unwrap();
    assert!(!node.actions.contains(&SemanticActionKind::ScrollRight));
    assert!(node.actions.contains(&SemanticActionKind::ScrollLeft));
    assert!(!runtime.dispatch_semantic_action(id, old.action));
    assert_eq!(scroll.offset(), 940.);

    let update = projection
        .sync(runtime.tree().semantics(), 1.)
        .unwrap()
        .into_accesskit();
    assert_eq!(projection.native_node_id(id), Some(native.0));
    let node = &update
        .nodes
        .iter()
        .find(|(node_id, _)| *node_id == native)
        .unwrap()
        .1;
    assert!(!node.supports_action(Action::ScrollLeft));
    assert!(node.supports_action(Action::ScrollRight));
    assert!(
        projection
            .translate_action(&request(Action::ScrollLeft))
            .is_none()
    );
    let next = projection
        .translate_action(&request(Action::ScrollRight))
        .unwrap();
    assert_eq!(next.node, id);
    assert_eq!(next.action, SemanticAction::ScrollLeft);
    assert!(runtime.dispatch_semantic_action(next.node, next.action));
    runtime
        .run_frame_at(viewport, t + Duration::from_millis(48))
        .unwrap();
    assert_eq!(scroll.offset(), 300.);
}
