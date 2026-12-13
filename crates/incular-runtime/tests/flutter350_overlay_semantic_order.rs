//! Logical accessibility ancestry remains separate from overlay paint ownership.

use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Offset, Rect, Size};
use incular_navigation::Overlay;
use incular_widgets::{
    OverlayPortal, OverlayPortalController, Semantics, SizedBox, TransientPresentation, Widget,
    internal::WidgetTree,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

/// overlay_portal_test.dart:280. Stop at the paint phase before publishing
/// the queued semantic update, then verify the changed label is published.
#[test]
fn an_overlay_label_change_is_pending_before_semantics_publication() {
    let text = Rc::new(Cell::new("msg"));
    let revision = Rc::new(Cell::new(0));
    let popup = Widget::stateful_builder(revision.clone(), {
        let text = text.clone();
        move |_| {
            Widget::from(Semantics::new(SizedBox::square(100.)).label(text.get()))
                .with_key("overlay label")
        }
    });
    let controller = OverlayPortalController::new();
    controller.show();
    let portal = OverlayPortal::new(incular_widgets::Text::new("overlay child"))
        .presentation(TransientPresentation::Overlay)
        .controller(controller)
        .overlay_child(popup);
    let overlay = Overlay::wrap(
        Semantics::new(portal)
            .container(true)
            .explicit_child_nodes(true),
    )
    .with_key("observed overlay");
    let mut tree = WidgetTree::new();
    tree.mount(
        incular_widgets::Directionality::new(
            incular_widgets::TextDirection::Ltr,
            Semantics::new(overlay).container(true),
        )
        .into(),
    )
    .unwrap();
    tree.set_semantics_enabled(true);
    let layout_and_paint = |tree: &mut WidgetTree| {
        tree.layout(Constraints::tight(VIEW)).unwrap();
        let _ = tree.paint();
    };
    layout_and_paint(&mut tree);
    tree.try_update_semantics().unwrap();
    let overlay = tree
        .element_with_key(&"observed overlay".into())
        .and_then(|element| tree.render_id(element))
        .unwrap();
    assert_eq!(tree.render_needs_semantics_update(overlay), Some(false));
    let labelled = |tree: &WidgetTree, label| {
        let matching: Vec<_> = tree
            .semantics()
            .iter()
            .filter_map(|(id, node)| (node.label.as_deref() == Some(label)).then_some(id))
            .collect();
        assert!(matching.len() <= 1);
        matching.first().copied()
    };
    let initial = labelled(&tree, "msg").expect("published initial popup label");

    text.set("msg2");
    revision.set(1);
    layout_and_paint(&mut tree);
    assert_eq!(tree.render_needs_semantics_update(overlay), Some(true));
    assert_eq!(labelled(&tree, "msg"), Some(initial));
    assert_eq!(labelled(&tree, "msg2"), None);

    tree.try_update_semantics().unwrap();
    assert_eq!(tree.render_needs_semantics_update(overlay), Some(false));
    assert_eq!(labelled(&tree, "msg"), None);
    assert_eq!(labelled(&tree, "msg2"), Some(initial));
}

/// overlay_portal_test.dart:3060. The bottom-aligned anchor and its
/// view-aligned popup have distinct paint positions but remain adjacent
/// in logical accessibility traversal.
#[test]
fn an_overlay_popup_projects_at_its_painted_location_in_semantic_order() {
    verify_popup_semantic_order(false);
}

#[test]
fn an_overlay_popup_is_a_logical_descendant_of_its_anchor() {
    verify_popup_semantic_order(true);
}

fn verify_popup_semantic_order(require_ownership: bool) {
    use accesskit::{NodeId, TreeId};
    use accesskit_consumer::Tree;
    use incular_accessibility::AccessKitProjection;
    use incular_runtime::Runtime;
    use incular_widgets::{
        CrossAxisAlignment, Directionality, MainAxisSize, Positioned, Row, Stack, TextDirection,
    };

    let label = |text, width| {
        Widget::from(Semantics::new(SizedBox::from_size(Size::new(width, 10.))).label(text))
    };
    let popup_actions = Rc::new(Cell::new(0));
    let portal = OverlayPortal::new(label("A", 10.))
        .presentation(TransientPresentation::Overlay)
        .show(true)
        .overlay_child_layout_builder({
            let popup_actions = popup_actions.clone();
            move |_, _| {
                let popup_actions = popup_actions.clone();
                let label = Semantics::new(SizedBox::from_size(Size::new(40., 10.)))
                    .label("BBBB")
                    .on_tap(move || popup_actions.set(popup_actions.get() + 1));
                Stack::new([Widget::from(Positioned::new(label).left(0.).top(0.))]).into()
            }
        });
    let row = Row::new([
        Widget::from(
            Semantics::new(portal)
                .container(true)
                .explicit_child_nodes(true),
        ),
        label("CC", 20.),
    ])
    .main_axis_size(MainAxisSize::Min)
    .cross_axis_alignment(CrossAxisAlignment::End);
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, Overlay::wrap(row)).into()).unwrap();
    runtime.set_platform_semantics_enabled(true);
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    let tree = runtime.tree().semantics();
    let mut pending = tree.roots().iter().rev().copied().collect::<Vec<_>>();
    let mut labels = Vec::new();
    while let Some(id) = pending.pop() {
        let node = tree.node(id).unwrap();
        if let Some(label) = node.label.as_deref() {
            labels.push((label, id, node.bounds));
        }
        pending.extend(node.children.iter().rev().copied());
    }
    let expected = [
        (
            "A",
            Rect::from_origin_size(Offset::new(0., 590.), Size::new(10., 10.)),
        ),
        (
            "BBBB",
            Rect::from_origin_size(Offset::ZERO, Size::new(40., 10.)),
        ),
        (
            "CC",
            Rect::from_origin_size(Offset::new(10., 590.), Size::new(20., 10.)),
        ),
    ];
    assert_eq!(
        labels
            .iter()
            .map(|(name, _, bounds)| (*name, *bounds))
            .collect::<Vec<_>>(),
        expected,
        "{}",
        runtime.tree().semantics_debug_dump(),
    );
    let [a, b, _] = labels.as_slice() else {
        unreachable!()
    };
    let mut pending = tree.node(a.1).unwrap().children.clone();
    let mut popup_under_anchor = false;
    while let Some(id) = pending.pop() {
        popup_under_anchor |= id == b.1;
        pending.extend(tree.node(id).unwrap().children.iter().copied());
    }
    if require_ownership {
        assert!(
            popup_under_anchor,
            "{}",
            runtime.tree().semantics_debug_dump()
        );
    }

    let mut projection = AccessKitProjection::new();
    let consumer = Tree::new(projection.sync(tree, 3.).unwrap().into_accesskit(), true);
    for (_, id, rect) in labels {
        let desktop = consumer
            .state()
            .node_by_tree_local_id(NodeId(projection.native_node_id(id).unwrap()), TreeId::ROOT)
            .unwrap()
            .bounding_box()
            .unwrap();
        assert_eq!(
            (desktop.x0, desktop.y0, desktop.x1, desktop.y1),
            (
                3. * f64::from(rect.origin.x),
                3. * f64::from(rect.origin.y),
                3. * f64::from(rect.origin.x + rect.size.width),
                3. * f64::from(rect.origin.y + rect.size.height),
            ),
        );
    }
    assert!(runtime.dispatch_semantic_action_at(
        Offset::new(3., 3.),
        incular_semantics::SemanticAction::Activate,
    ));
    assert_eq!(popup_actions.get(), 1);
}

/// Flutter :1096 rejects a missing explicit Overlay. Incular intentionally
/// uses the owning view's surface for the same declaration.
#[test]
fn the_implicit_view_overlay_works_without_a_manual_overlay() {
    use std::{cell::Cell, rc::Rc};

    use incular_core::{Color, InputEvent, PointerPhase};
    use incular_rendering::PaintCommand;
    use incular_runtime::Runtime;
    use incular_widgets::{
        Align, Alignment, GestureDetector, HitTestBehavior, OverlayPortalController, Positioned,
        Stack,
    };

    const INK: Color = Color::from_argb32(0xffba7722);
    let controller = OverlayPortalController::new();
    controller.show();
    let hits = Rc::new(Cell::new(0));
    let popup = OverlayPortal::new(SizedBox::square(10.))
        .controller(controller.clone())
        .presentation(TransientPresentation::Overlay)
        .overlay_child_layout_builder({
            let hits = hits.clone();
            move |_, info| {
                assert_eq!(info.overlay_size, VIEW);
                let hit = GestureDetector::new(Widget::box_(Size::new(18., 12.), INK))
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap_down({
                        let hits = hits.clone();
                        move |_| hits.set(hits.get() + 1)
                    });
                Stack::new([Widget::from(
                    Positioned::new(Widget::from(hit).with_key("implicit ink"))
                        .left(60.)
                        .top(32.),
                )])
                .into()
            }
        });
    let root = Align::new(Alignment::TOP_LEFT, SizedBox::square(50.).child(popup));
    let mut runtime = Runtime::new(root.into()).unwrap();
    let frame = |runtime: &mut Runtime| {
        let (list, _) = runtime.run_frame(Constraints::tight(VIEW)).unwrap();
        list.expanded()
            .commands()
            .iter()
            .filter(|cmd| matches!(cmd, PaintCommand::Rect { color, .. } if *color == INK))
            .count()
    };
    assert_eq!(frame(&mut runtime), 1);
    let tree = runtime.tree();
    let target = tree.element_with_key(&"implicit ink".into()).unwrap();
    assert_eq!(
        tree.element_bounds(target),
        Some(Rect::from_origin_size(
            Offset::new(60., 32.),
            Size::new(18., 12.)
        )),
    );
    assert_eq!(runtime.transient_surfaces().len(), 1);

    let activate = |runtime: &mut Runtime| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(62., 34.),
            });
        }
    };
    activate(&mut runtime);
    assert_eq!(hits.get(), 1);
    controller.hide();
    assert_eq!(frame(&mut runtime), 0);
    activate(&mut runtime);
    assert_eq!(hits.get(), 1);
}
