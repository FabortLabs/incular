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
