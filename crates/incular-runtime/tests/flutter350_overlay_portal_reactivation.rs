use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Column, Directionality, GestureDetector, GlobalKey, OverlayHost, OverlayPortal,
    OverlayPortalController, Positioned, SizedBox, Stack, TextDirection, TransientDismissPolicy,
    Widget,
    internal::{ElementId, Key, WidgetTree},
};

const INK: Color = Color::rgba(213, 31, 103, 255);

fn frame(runtime: &mut Runtime) -> DisplayList {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap()
        .0
}

fn actual_ink(display: &DisplayList) -> usize {
    display
        .expanded()
        .commands()
        .iter()
        .filter(|command| matches!(command, PaintCommand::Rect { color, .. } if *color == INK))
        .count()
}

fn tap(runtime: &mut Runtime, point: Offset) {
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::PointerWithId {
            pointer: 1,
            phase,
            position: point,
        });
    }
}

fn portal(controller: &OverlayPortalController, taps: Rc<Cell<usize>>) -> OverlayPortal {
    let target = GestureDetector::new(Widget::box_(Size::new(30., 22.), INK))
        .on_tap(move || taps.set(taps.get() + 1));
    OverlayPortal::new(SizedBox::square(8.))
        .controller(controller.clone())
        .dismiss_policy(TransientDismissPolicy::tooltip())
        .anchor_point(Offset::new(40., 36.))
        .overlay_child(Widget::from(target).with_key("live portal target"))
}

fn target(runtime: &Runtime) -> ElementId {
    runtime
        .tree()
        .element_with_key(&Key::from("live portal target"))
        .unwrap()
}

fn reparented_host(hide_during_move: bool) {
    let controller = OverlayPortalController::new();
    let taps = Rc::new(Cell::new(0));
    let owner_key = GlobalKey::new();
    let owner = Widget::from(Directionality::new(
        TextDirection::Ltr,
        OverlayHost::new(portal(&controller, taps.clone())),
    ))
    .with_key(owner_key);
    let scene = |wrapped| {
        let child = if wrapped {
            SizedBox::new().child(owner.clone()).into()
        } else {
            owner.clone()
        };
        Widget::from(Column::new([child]))
    };
    controller.show();
    let mut runtime = Runtime::new(scene(false)).unwrap();
    assert_eq!(actual_ink(&frame(&mut runtime)), 1);
    let old_target = target(&runtime);
    let old_owner = runtime.tree().element_with_key(&owner_key.into()).unwrap();
    let point = runtime.tree().element_bounds(old_target).unwrap().origin + Offset::new(5., 5.);
    tap(&mut runtime, point);
    assert_eq!(taps.get(), 1);
    if hide_during_move {
        controller.hide();
    }
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(true))
        .unwrap();
    let painted = frame(&mut runtime);
    assert_eq!(
        runtime.tree().element_with_key(&owner_key.into()),
        Some(old_owner)
    );
    assert_eq!(
        runtime.transient_surfaces().len(),
        usize::from(!hide_during_move)
    );
    if hide_during_move {
        assert_eq!(actual_ink(&painted), 0);
        assert!(
            runtime
                .tree()
                .element_with_key(&Key::from("live portal target"))
                .is_none()
        );
        tap(&mut runtime, point);
        assert_eq!(taps.get(), 1, "a retired popup cannot capture pointer hits");
    } else {
        assert_eq!(actual_ink(&painted), 1);
        assert_eq!(target(&runtime), old_target);
        tap(&mut runtime, point);
        assert_eq!(taps.get(), 2);
    }
}

#[test]
fn a_live_portal_survives_reparenting_the_globally_keyed_overlay_ancestor() {
    reparented_host(false);
}

#[test]
fn hiding_during_the_same_ancestor_move_leaves_no_popup_or_pointer_target() {
    reparented_host(true);
}

#[test]
fn moving_a_visible_keyed_portal_to_another_column_slot_preserves_its_child() {
    let controller = OverlayPortalController::new();
    let taps = Rc::new(Cell::new(0));
    let portal_key = GlobalKey::new();
    let keyed = Widget::from(portal(&controller, taps)).with_key(portal_key);
    let other: Widget = SizedBox::square(15.).into();
    let scene = |swapped| {
        let pair = if swapped {
            [other.clone(), keyed.clone()]
        } else {
            [keyed.clone(), other.clone()]
        };
        Directionality::new(TextDirection::Ltr, OverlayHost::new(Column::new(pair))).into()
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    frame(&mut runtime);
    controller.show();
    assert_eq!(actual_ink(&frame(&mut runtime)), 1);
    let original = target(&runtime);
    let portal_id = runtime.tree().element_with_key(&portal_key.into()).unwrap();
    let original_anchor_y = runtime.tree().element_bounds(portal_id).unwrap().origin.y;
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(true))
        .unwrap();
    assert_eq!(actual_ink(&frame(&mut runtime)), 1);
    assert_eq!(
        runtime.tree().element_with_key(&portal_key.into()),
        Some(portal_id)
    );
    assert_eq!(
        runtime.tree().element_bounds(portal_id).unwrap().origin.y,
        original_anchor_y + 15.
    );
    assert_eq!(target(&runtime), original);
}

fn contains(tree: &WidgetTree, from: ElementId, target: ElementId) -> bool {
    from == target
        || tree
            .children(from)
            .unwrap_or_default()
            .iter()
            .any(|&id| contains(tree, id, target))
}

#[test]
fn a_loosely_positioned_overlay_child_appears_in_the_live_tree_walk() {
    let controller = OverlayPortalController::new();
    let target_key = Key::from("positioned overlay child");
    let portal = OverlayPortal::new(SizedBox::shrink())
        .controller(controller.clone())
        .overlay_child(Widget::from(SizedBox::shrink()).with_key(target_key.clone()));
    let column =
        Stack::new([Positioned::new(portal).top(0.).left(0.)]).text_direction(TextDirection::Ltr);
    let root = OverlayHost::new(column);
    let mut runtime = Runtime::new(root.into()).unwrap();
    frame(&mut runtime);
    assert!(runtime.tree().element_with_key(&target_key).is_none());
    controller.show();
    frame(&mut runtime);
    let target = runtime.tree().element_with_key(&target_key).unwrap();
    assert!(contains(
        runtime.tree(),
        runtime.tree().root().unwrap(),
        target
    ));
    fn clean(tree: &WidgetTree, element: ElementId) -> bool {
        !tree
            .render_id(element)
            .and_then(|id| tree.render_needs_layout(id))
            .unwrap_or(false)
            && tree
                .children(element)
                .unwrap_or_default()
                .iter()
                .all(|id| clean(tree, *id))
    }
    assert!(clean(runtime.tree(), runtime.tree().root().unwrap()));
}

fn fifty_tight_wrappers(mut child: Widget) -> Widget {
    for _ in 0..50 {
        child = SizedBox::new().width(50.).height(50.).child(child).into();
    }
    child
}

#[test]
fn swapping_anchor_and_popup_keeps_the_open_contents_focus_and_hit_target() {
    use incular_widgets::{Align, Alignment, Focus, FocusNode, StateSetter, StatefulBuilder};
    use std::cell::RefCell;

    let keys = [GlobalKey::new(), GlobalKey::new()];
    let focus = FocusNode::new();
    let changes = Rc::new(RefCell::new(Vec::new()));
    let hits = Rc::new(RefCell::new(Vec::new()));
    let setter = Rc::new(RefCell::new(None::<StateSetter>));
    let count = Rc::new(Cell::new(0));
    let build_a = StatefulBuilder::new({
        let setter = setter.clone();
        let hits = hits.clone();
        let count = count.clone();
        move |_, handle| {
            if setter.borrow().is_none() {
                *setter.borrow_mut() = Some(handle);
            }
            GestureDetector::new(Widget::box_(Size::new(50., 50.), INK))
                .on_tap({
                    let hits = hits.clone();
                    let count = count.clone();
                    move || hits.borrow_mut().push((1, count.get()))
                })
                .into()
        }
    });
    let a = Widget::from(Focus::new(build_a).node(focus.clone()).on_focus_change({
        let changes = changes.clone();
        move |focused| changes.borrow_mut().push(focused)
    }))
    .with_key(keys[0]);
    let b = Widget::from(
        GestureDetector::new(Widget::box_(Size::new(50., 50.), Color::WHITE)).on_tap({
            let hits = hits.clone();
            move || hits.borrow_mut().push((2, 0))
        }),
    )
    .with_key(keys[1]);
    let controller = OverlayPortalController::new();
    controller.show();
    let scene = |swap| {
        let (base, overlay) = if swap {
            (b.clone(), a.clone())
        } else {
            (a.clone(), b.clone())
        };
        let portal = OverlayPortal::new(base)
            .controller(controller.clone())
            .presentation(incular_widgets::TransientPresentation::Overlay)
            .anchor_point(Offset::new(155., 99.))
            .overlay_child(overlay);
        OverlayHost::new(Align::new(
            Alignment::TOP_LEFT,
            fifty_tight_wrappers(portal.into()),
        ))
        .into()
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    frame(&mut runtime);
    focus.request_focus();
    frame(&mut runtime);
    let original = setter.borrow().as_ref().unwrap().clone();
    assert!(original.set_state(|| count.set(7)));
    frame(&mut runtime);
    let id = |runtime: &Runtime, index| {
        runtime
            .tree()
            .element_with_key(&Key::Global(keys[index]))
            .unwrap()
    };
    let center = |runtime: &Runtime, index| {
        let rect = runtime.tree().element_bounds(id(runtime, index)).unwrap();
        rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.)
    };
    let ids = [id(&runtime, 0), id(&runtime, 1)];
    let (old_a, old_b) = (center(&runtime, 0), center(&runtime, 1));
    assert_ne!(old_a, old_b);
    assert!(focus.has_primary_focus());
    assert_eq!(*changes.borrow(), [true]);

    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(true))
        .unwrap();
    frame(&mut runtime);
    assert_eq!([id(&runtime, 0), id(&runtime, 1)], ids);
    assert_eq!((center(&runtime, 0), center(&runtime, 1)), (old_b, old_a));
    assert!(focus.has_primary_focus());
    assert_eq!(
        *changes.borrow(),
        [true],
        "moving an existing focus node should not blur it"
    );
    assert!(
        original.set_state(|| count.set(8)),
        "the original mounted state stays live"
    );
    frame(&mut runtime);
    tap(&mut runtime, old_a);
    tap(&mut runtime, old_b);
    assert_eq!(*hits.borrow(), [(2, 0), (1, 8)]);
}

#[test]
fn a_hiding_portal_can_transfer_both_keyed_children_to_a_showing_portal() {
    use incular_widgets::{Align, Alignment};
    use std::cell::RefCell;

    let first = OverlayPortalController::new();
    let second = OverlayPortalController::new();
    second.show();
    let keys = [GlobalKey::new(), GlobalKey::new()];
    let hits = Rc::new(RefCell::new(Vec::new()));
    let child = |index: usize, color| {
        Widget::from(
            GestureDetector::new(Widget::box_(Size::new(50., 50.), color)).on_tap({
                let hits = hits.clone();
                move || hits.borrow_mut().push(index)
            }),
        )
        .with_key(keys[index])
    };
    let a = child(0, INK);
    let b = child(1, Color::WHITE);
    let empty = || Widget::from(SizedBox::shrink());
    let scene = |transfer| {
        let one = OverlayPortal::new(if transfer { a.clone() } else { empty() })
            .controller(first.clone())
            .presentation(incular_widgets::TransientPresentation::Overlay)
            .anchor_point(Offset::new(155., 99.))
            .overlay_child(if transfer { b.clone() } else { empty() });
        let two = OverlayPortal::new(if transfer { empty() } else { b.clone() })
            .controller(second.clone())
            .presentation(incular_widgets::TransientPresentation::Overlay)
            .anchor_point(Offset::new(390., 115.))
            .overlay_child(if transfer { empty() } else { a.clone() });
        OverlayHost::new(Align::new(
            Alignment::TOP_LEFT,
            Column::new([Widget::from(one), fifty_tight_wrappers(two.into())]),
        ))
        .into()
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    frame(&mut runtime);
    let id = |runtime: &Runtime, index| {
        runtime
            .tree()
            .element_with_key(&Key::Global(keys[index]))
            .unwrap()
    };
    let ids = [id(&runtime, 0), id(&runtime, 1)];
    let old_overlay = runtime.transient_surfaces().first().unwrap().content_rect;
    first.show();
    second.hide();
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(true))
        .unwrap();
    frame(&mut runtime);
    assert_eq!([id(&runtime, 0), id(&runtime, 1)], ids);
    assert_eq!(runtime.transient_surfaces().len(), 1);
    let new_overlay = runtime.transient_surfaces()[0].content_rect;
    assert!(!new_overlay.intersects(old_overlay));
    tap(&mut runtime, old_overlay.origin + Offset::new(8., 8.));
    assert!(
        hits.borrow().is_empty(),
        "nothing uses the old window-space region"
    );
    tap(&mut runtime, new_overlay.origin + Offset::new(8., 8.));
    assert_eq!(*hits.borrow(), [1]);
}
#[test]
fn removing_an_old_overlay_host_transfers_the_popup_and_its_live_insets() {
    use incular_config::{EdgeInsets, RuntimeEnvironment};
    use incular_widgets::MediaQuery;

    let controller = OverlayPortalController::new();
    controller.show();
    let hosts = [GlobalKey::new(), GlobalKey::new()];
    let portal_key = GlobalKey::new();
    let popup_key = GlobalKey::new();
    let last_padding = Rc::new(Cell::new(None));
    let description = Widget::from(
        OverlayPortal::new(SizedBox::square(20.))
            .controller(controller.clone())
            .presentation(incular_widgets::TransientPresentation::Overlay)
            .overlay_child_builder({
                let last_padding = last_padding.clone();
                move |context| {
                    last_padding.set(context.media_query_padding());
                    Widget::box_(Size::new(30., 22.), INK).with_key(popup_key)
                }
            }),
    )
    .with_key(portal_key);
    let scene = |new_owner: bool| {
        let padding = if new_owner { 25. } else { 10. };
        let host = Widget::from(OverlayHost::new(description.clone()))
            .with_key(hosts[usize::from(new_owner)]);
        let environment = RuntimeEnvironment {
            viewport: Size::new(800., 600.),
            safe_insets: EdgeInsets::all(padding),
            ..RuntimeEnvironment::default()
        };
        Directionality::new(TextDirection::Ltr, MediaQuery::new(environment, host)).into()
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    assert_eq!(actual_ink(&frame(&mut runtime)), 1);
    let first_id = runtime
        .tree()
        .element_with_key(&Key::Global(popup_key))
        .unwrap();
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::Global(hosts[0]))
            .is_some()
    );
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::Global(hosts[1]))
            .is_none()
    );
    assert_eq!(last_padding.get(), Some(EdgeInsets::all(10.)));

    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(true))
        .unwrap();
    assert_eq!(actual_ink(&frame(&mut runtime)), 1);
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::Global(hosts[0]))
            .is_none()
    );
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::Global(hosts[1]))
            .is_some()
    );
    assert_eq!(
        runtime.tree().element_with_key(&Key::Global(popup_key)),
        Some(first_id)
    );
    assert_eq!(last_padding.get(), Some(EdgeInsets::all(25.)));
    assert_eq!(runtime.transient_surfaces().len(), 1);
}
