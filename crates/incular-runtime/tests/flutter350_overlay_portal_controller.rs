use std::{cell::RefCell, rc::Rc};

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Align, Column, Directionality, GestureDetector, OverlayPortal, OverlayPortalController,
    SizedBox, Table, TableRow, TransientDismissPolicy, Widget, internal::Key,
};

const FIRST: Color = Color::rgba(204, 39, 67, 255);
const SECOND: Color = Color::rgba(28, 155, 92, 255);

fn frame(runtime: &mut Runtime, size: Size) -> DisplayList {
    runtime.run_frame(Constraints::tight(size)).unwrap().0
}

fn order(list: &DisplayList) -> Vec<Color> {
    list.expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. } if *color == FIRST || *color == SECOND => Some(*color),
            _ => None,
        })
        .collect()
}

fn pointer(runtime: &mut Runtime, point: Offset) {
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::PointerWithId {
            pointer: 1,
            phase,
            position: point,
        });
    }
}

#[test]
fn showing_an_open_overlay_reorders_paint_and_pointer_hits_without_remounting_it() {
    let first = OverlayPortalController::new();
    let second = OverlayPortalController::new();
    second.show();
    let taps = Rc::new(RefCell::new(Vec::new()));
    let portal = |name: &'static str, controller, color| {
        OverlayPortal::new(SizedBox::square(10.))
            .controller(controller)
            .anchor_point(Offset::new(25., 25.))
            .dismiss_policy(TransientDismissPolicy::tooltip())
            .overlay_child_builder({
                let taps = taps.clone();
                move |_| {
                    let taps = taps.clone();
                    Widget::from(
                        GestureDetector::new(Widget::box_(Size::new(40., 30.), color))
                            .on_tap(move || taps.borrow_mut().push(name)),
                    )
                    .with_key(name)
                }
            })
    };
    let mut runtime = Runtime::new(
        Column::new([
            portal("first", first.clone(), FIRST),
            portal("second", second.clone(), SECOND),
        ])
        .into(),
    )
    .unwrap();
    let bounds = Size::new(200., 200.);
    assert_eq!(order(&frame(&mut runtime, bounds)), [SECOND]);
    let first_id = Key::from("first");
    let second_id = Key::from("second");
    let existing_second = runtime.tree().element_with_key(&second_id).unwrap();
    assert!(runtime.tree().element_with_key(&first_id).is_none());

    first.show();
    assert_eq!(order(&frame(&mut runtime, bounds)), [SECOND, FIRST]);
    let existing_first = runtime.tree().element_with_key(&first_id).unwrap();
    let point = runtime
        .tree()
        .element_bounds(existing_first)
        .unwrap()
        .origin
        + Offset::new(8., 8.);
    pointer(&mut runtime, point);
    assert_eq!(&*taps.borrow(), &["first"]);

    second.show();
    assert_eq!(order(&frame(&mut runtime, bounds)), [FIRST, SECOND]);
    assert_eq!(
        runtime.tree().element_with_key(&first_id),
        Some(existing_first)
    );
    assert_eq!(
        runtime.tree().element_with_key(&second_id),
        Some(existing_second)
    );
    pointer(&mut runtime, point);
    assert_eq!(&*taps.borrow(), &["first", "second"]);

    second.hide();
    first.hide();
    assert!(order(&frame(&mut runtime, bounds)).is_empty());
    assert!(runtime.transient_surfaces().is_empty());
    assert!(runtime.tree().element_with_key(&first_id).is_none());
    assert!(runtime.tree().element_with_key(&second_id).is_none());
}

#[test]
fn hiding_an_overlay_and_removing_its_whole_declaration_in_one_frame_is_safe() {
    let controller = OverlayPortalController::new();
    controller.show();
    let portal = OverlayPortal::new(SizedBox::square(10.))
        .controller(controller.clone())
        .overlay_child(Widget::box_(Size::new(20., 20.), FIRST));
    let make = |visible| {
        Directionality::new(
            TextDirection::Ltr,
            if visible {
                Widget::from(Column::new([portal.clone()]))
            } else {
                Column::new([SizedBox::square(1.)]).into()
            },
        )
        .into()
    };
    let mut runtime = Runtime::new(make(true)).unwrap();
    let bounds = Size::new(200., 200.);
    assert_eq!(order(&frame(&mut runtime, bounds)), [FIRST]);
    controller.hide();
    runtime
        .schedule_update(runtime.tree().root().unwrap(), make(false))
        .unwrap();
    assert!(order(&frame(&mut runtime, bounds)).is_empty());
    assert!(runtime.transient_surfaces().is_empty());
}

#[test]
fn a_premounted_show_inside_a_deferred_table_cell_gets_actual_layout() {
    let controller = OverlayPortalController::new();
    controller.show();
    let portal = OverlayPortal::new(SizedBox::square(10.))
        .controller(controller)
        .overlay_child_layout_builder(|_, _| {
            Align::new(
                Alignment::TOP_LEFT,
                Widget::from(SizedBox::square(10.)).with_key("overlay child"),
            )
            .into()
        });
    let table = Table::from_rows([TableRow::new([portal])]).unwrap();
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, table).into()).unwrap();
    frame(&mut runtime, Size::new(800., 600.));
    let overlay = runtime
        .tree()
        .element_with_key(&Key::from("overlay child"))
        .unwrap();
    assert_eq!(
        runtime.tree().element_bounds(overlay).unwrap().size,
        Size::new(10., 10.)
    );
}

#[test]
fn showing_on_a_zero_area_view_does_not_crash_or_paint_ink() {
    let controller = OverlayPortalController::new();
    let portal = OverlayPortal::new(SizedBox::shrink())
        .controller(controller.clone())
        .overlay_child(SizedBox::shrink());
    let mut runtime = Runtime::new(Align::new(Alignment::CENTER, portal).into()).unwrap();
    frame(&mut runtime, Size::ZERO);
    controller.show();
    assert!(controller.is_showing());
    assert!(order(&frame(&mut runtime, Size::ZERO)).is_empty());
    assert_eq!(runtime.tree().root_layout_size(), Some(Size::ZERO));
}

#[test]
fn controller_order_and_popup_survive_a_live_global_key_reparent() {
    use incular_widgets::GlobalKey;

    let first = OverlayPortalController::new();
    let second = OverlayPortalController::new();
    first.show();
    second.show();
    let identity = GlobalKey::new();
    let first_portal = Widget::from(
        OverlayPortal::new(Widget::from(SizedBox::square(10.)).with_key("anchor A"))
            .controller(first.clone())
            .anchor_point(Offset::new(30., 20.))
            .overlay_child_builder(|_| {
                Widget::box_(Size::new(40., 30.), FIRST).with_key("popup A")
            }),
    )
    .with_key(identity);
    let second_portal = Widget::from(
        OverlayPortal::new(SizedBox::square(10.))
            .controller(second)
            .anchor_point(Offset::new(30., 20.))
            .overlay_child_builder(|_| Widget::box_(Size::new(40., 30.), SECOND)),
    );
    let scene = |nested| {
        Widget::from(Column::new([
            if nested {
                SizedBox::new().child(first_portal.clone()).into()
            } else {
                first_portal.clone()
            },
            second_portal.clone(),
        ]))
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    let bounds = Size::new(200., 200.);
    assert_eq!(order(&frame(&mut runtime, bounds)), [FIRST, SECOND]);
    let anchor = Key::from("anchor A");
    let popup = Key::from("popup A");
    let anchor_id = runtime.tree().element_with_key(&anchor).unwrap();
    let popup_id = runtime.tree().element_with_key(&popup).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(true)).unwrap();
    assert_eq!(order(&frame(&mut runtime, bounds)), [FIRST, SECOND]);
    assert_eq!(runtime.tree().element_with_key(&anchor), Some(anchor_id));
    assert_eq!(runtime.tree().element_with_key(&popup), Some(popup_id));

    first.hide();
    runtime.schedule_update(root, scene(false)).unwrap();
    assert_eq!(order(&frame(&mut runtime, bounds)), [SECOND]);
    assert_eq!(runtime.tree().element_with_key(&anchor), Some(anchor_id));
    assert!(runtime.tree().element_with_key(&popup).is_none());
    assert_eq!(runtime.transient_surfaces().len(), 1);
}

#[test]
fn duplicate_live_controller_owners_are_rejected_even_while_hidden() {
    use incular_widgets::internal::TreeError;

    let controller = OverlayPortalController::new();
    let portal = || {
        OverlayPortal::new(SizedBox::square(10.))
            .controller(controller.clone())
            .overlay_child(SizedBox::square(20.))
    };
    let mut runtime = Runtime::new(Column::new([portal(), portal()]).into()).unwrap();
    let bounds = Constraints::tight(Size::new(200., 100.));
    let error = runtime
        .run_frame(bounds)
        .expect_err("duplicate live controllers are invalid");
    let message = error.to_string();
    assert!(matches!(error,
        TreeError::DuplicateOverlayPortalController { owner, attempted, .. } if owner != attempted
    ));
    let (attach, owned) = (
        message.find("Failed to attach").unwrap(),
        message.find("It is already attached to").unwrap(),
    );
    assert!(attach < owned);
}

#[test]
fn show_pending_before_global_reparent_remains_attached_to_the_new_location() {
    use incular_widgets::GlobalKey;

    let controller = OverlayPortalController::new();
    let portal = Widget::from(
        OverlayPortal::new(Widget::from(SizedBox::square(12.)).with_key("shifted anchor"))
            .controller(controller.clone())
            .overlay_child(Widget::box_(Size::new(40., 30.), FIRST).with_key("shifted popup")),
    )
    .with_key(GlobalKey::new());
    let scene = |moved| {
        Widget::from(Column::new([if moved {
            SizedBox::new().child(portal.clone()).into()
        } else {
            portal.clone()
        }]))
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    let bounds = Size::new(200., 200.);
    assert!(order(&frame(&mut runtime, bounds)).is_empty());
    let root = runtime.tree().root().unwrap();
    let anchor = Key::from("shifted anchor");
    let old_anchor = runtime.tree().element_with_key(&anchor).unwrap();
    controller.show();
    runtime.schedule_update(root, scene(true)).unwrap();
    assert_eq!(order(&frame(&mut runtime, bounds)), [FIRST]);
    assert!(controller.is_showing());
    assert_eq!(runtime.tree().element_with_key(&anchor), Some(old_anchor));
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("shifted popup"))
            .is_some()
    );
    assert_eq!(runtime.transient_surfaces().len(), 1);
}

#[test]
fn controller_ownership_cannot_be_stolen_by_another_view_and_releases_on_removal() {
    use incular_widgets::internal::TreeError;

    let controller = OverlayPortalController::new();
    let widget = || {
        Widget::from(
            OverlayPortal::new(SizedBox::square(10.))
                .controller(controller.clone())
                .overlay_child(Widget::box_(Size::new(20., 20.), FIRST)),
        )
    };
    let size = Size::new(200., 100.);
    let mut original = Runtime::new(Column::new([widget()]).into()).unwrap();
    controller.show();
    assert_eq!(order(&frame(&mut original, size)), [FIRST]);

    let mut other = Runtime::new(widget()).unwrap();
    let error = other
        .run_frame(Constraints::tight(size))
        .expect_err("a different view cannot steal a mounted controller");
    assert!(
        matches!(error, TreeError::DuplicateOverlayPortalController { owner_tree, .. }
        if owner_tree == original.tree().tree_id())
    );
    drop(other);
    assert!(controller.is_showing());
    assert_eq!(order(&frame(&mut original, size)), [FIRST]);

    original
        .schedule_update(
            original.tree().root().unwrap(),
            Column::new([SizedBox::shrink()]).into(),
        )
        .unwrap();
    assert!(order(&frame(&mut original, size)).is_empty());
    assert!(!controller.is_showing());

    let mut replacement = Runtime::new(widget()).unwrap();
    assert!(order(&frame(&mut replacement, size)).is_empty());
    controller.show();
    assert_eq!(order(&frame(&mut replacement, size)), [FIRST]);

    drop(replacement);
    assert!(!controller.is_showing());
    controller.show();
    let mut next = Runtime::new(widget()).unwrap();
    assert_eq!(order(&frame(&mut next, size)), [FIRST]);
}

#[test]
fn a_hidden_popup_builder_never_runs_until_show() {
    use std::cell::Cell;

    let controller = OverlayPortalController::new();
    let shown = Rc::new(Cell::new(false));
    let portal = OverlayPortal::new(SizedBox::shrink())
        .controller(controller.clone())
        .overlay_child_builder({
            let shown = shown.clone();
            move |_| {
                assert!(shown.get(), "hidden portal should not build popup content");
                Widget::box_(Size::new(20., 20.), FIRST)
            }
        });
    let mut runtime = Runtime::new(portal.into()).unwrap();
    let size = Size::new(200., 100.);
    assert!(order(&frame(&mut runtime, size)).is_empty());
    assert!(runtime.transient_surfaces().is_empty());

    shown.set(true);
    controller.show();
    assert_eq!(order(&frame(&mut runtime, size)), [FIRST]);
    shown.set(false);
    controller.hide();
    assert!(order(&frame(&mut runtime, size)).is_empty());
}

#[test]
fn controller_replacement_preserves_visible_popup_and_uses_the_latest_show_order() {
    let original = OverlayPortalController::new();
    let sibling = OverlayPortalController::new();
    let replacement = OverlayPortalController::new();
    original.show();
    sibling.show();
    let taps = Rc::new(RefCell::new(Vec::new()));
    let scene = |controller: OverlayPortalController| {
        let portal = |controller, color, key: &'static str| {
            let taps = taps.clone();
            let child: Widget = GestureDetector::new(Widget::box_(Size::new(40., 30.), color))
                .on_tap(move || taps.borrow_mut().push(key))
                .into();
            OverlayPortal::new(SizedBox::square(10.))
                .controller(controller)
                .anchor_point(Offset::new(25., 25.))
                .dismiss_policy(TransientDismissPolicy::tooltip())
                .overlay_child(child.with_key(key))
        };
        Widget::from(Column::new([
            portal(controller, FIRST, "changed popup"),
            portal(sibling.clone(), SECOND, "sibling popup"),
        ]))
    };
    let mut runtime = Runtime::new(scene(original.clone())).unwrap();
    let bounds = Size::new(200., 200.);
    assert_eq!(order(&frame(&mut runtime, bounds)), [FIRST, SECOND]);
    let root = runtime.tree().root().unwrap();
    let popup = Key::from("changed popup");
    let retained = runtime.tree().element_with_key(&popup).unwrap();
    let hit = |runtime: &mut Runtime, expected| {
        let point = runtime.tree().element_bounds(retained).unwrap().origin + Offset::new(8., 8.);
        pointer(runtime, point);
        assert_eq!(taps.borrow_mut().pop(), Some(expected));
    };
    hit(&mut runtime, "sibling popup");

    // Flutter retains the portal's show and its paint slot, not the old
    // controller's attachment. A fresh controller starts with no pending show.
    runtime
        .schedule_update(root, scene(replacement.clone()))
        .unwrap();
    assert_eq!(order(&frame(&mut runtime, bounds)), [FIRST, SECOND]);
    assert_eq!(runtime.tree().element_with_key(&popup), Some(retained));
    assert!(!original.is_showing());
    assert!(replacement.is_showing());
    hit(&mut runtime, "sibling popup");
    original.show();
    assert_eq!(order(&frame(&mut runtime, bounds)), [FIRST, SECOND]);

    // A detached show later than the portal's current order raises it on swap.
    runtime
        .schedule_update(root, scene(original.clone()))
        .unwrap();
    assert_eq!(order(&frame(&mut runtime, bounds)), [SECOND, FIRST]);
    assert_eq!(runtime.tree().element_with_key(&popup), Some(retained));
    assert!(!replacement.is_showing());
    assert!(original.is_showing());
    hit(&mut runtime, "changed popup");

    // An older detached show must not undo the current portal order.
    replacement.show();
    sibling.show();
    original.show();
    assert_eq!(order(&frame(&mut runtime, bounds)), [SECOND, FIRST]);
    runtime
        .schedule_update(root, scene(replacement.clone()))
        .unwrap();
    assert_eq!(order(&frame(&mut runtime, bounds)), [SECOND, FIRST]);
    assert_eq!(runtime.tree().element_with_key(&popup), Some(retained));

    hit(&mut runtime, "changed popup");
    replacement.hide();
    assert_eq!(order(&frame(&mut runtime, bounds)), [SECOND]);
    assert!(runtime.tree().element_with_key(&popup).is_none());
}

#[test]
fn positioned_popup_keeps_its_origin_while_its_explicit_size_changes() {
    use incular_widgets::{Positioned, Stack};

    let controller = OverlayPortalController::new();
    controller.show();
    let scene = |dimensions| {
        OverlayPortal::new(SizedBox::shrink())
            .controller(controller.clone())
            .overlay_child_layout_builder(move |_, _| {
                Stack::new([Positioned::new(
                    Widget::box_(Size::ZERO, FIRST).with_key("positioned popup contents"),
                )
                .width(dimensions)
                .height(dimensions)])
                .into()
            })
            .into()
    };
    let mut runtime = Runtime::new(scene(30.)).unwrap();
    let bounds = Size::new(800., 600.);
    let popup = Key::from("positioned popup contents");
    frame(&mut runtime, bounds);
    let retained = runtime.tree().element_with_key(&popup).unwrap();
    let geometry = runtime.tree().element_bounds(retained).unwrap();
    assert_eq!(geometry.origin, Offset::ZERO);
    assert_eq!(geometry.size, Size::new(30., 30.));

    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(50.))
        .unwrap();
    frame(&mut runtime, bounds);
    assert_eq!(runtime.tree().element_with_key(&popup), Some(retained));
    let geometry = runtime.tree().element_bounds(retained).unwrap();
    assert_eq!(geometry.origin, Offset::ZERO);
    assert_eq!(geometry.size, Size::new(50., 50.));
}

/// Flutter's overlay is a `Stack`, so a `Positioned` overlay child needs no
/// placement of its own.
#[test]
fn a_positioned_overlay_child_places_itself_in_the_overlay() {
    use incular_widgets::{Align, Alignment, Positioned};

    let controller = OverlayPortalController::new();
    controller.show();
    let portal = OverlayPortal::new(SizedBox::square(20.))
        .controller(controller.clone())
        .overlay_child(
            Positioned::new(Widget::box_(Size::new(30., 40.), FIRST).with_key("popup"))
                .right(10.)
                .top(25.),
        );
    let scene = Align::new(Alignment::BOTTOM_LEFT, portal);
    let mut runtime = Runtime::new(scene.into()).unwrap();
    frame(&mut runtime, Size::new(800., 600.));
    let popup = runtime
        .tree()
        .element_with_key(&Key::from("popup"))
        .unwrap();
    let bounds = runtime.tree().element_bounds(popup).unwrap();
    assert_eq!(bounds.origin, Offset::new(760., 25.));
    assert_eq!(bounds.size, Size::new(30., 40.));
}

#[test]
fn moving_positioned_one_pixel_popup_updates_hits_without_leaving_a_stale_region() {
    use incular_widgets::{Positioned, Stack};
    use std::cell::Cell;

    let controller = OverlayPortalController::new();
    controller.show();
    let hits = Rc::new(Cell::new(0));
    let scene = |offset| {
        let hits = hits.clone();
        OverlayPortal::new(SizedBox::shrink())
            .controller(controller.clone())
            .dismiss_policy(TransientDismissPolicy::tooltip())
            .overlay_child_layout_builder(move |_, _| {
                let hits = hits.clone();
                Stack::new([Positioned::new(
                    GestureDetector::new(
                        Widget::box_(Size::new(1., 1.), FIRST).with_key("one pixel popup"),
                    )
                    .on_tap(move || hits.set(hits.get() + 1)),
                )
                .left(offset)
                .top(offset)
                .width(1.)
                .height(1.)])
                .into()
            })
            .into()
    };
    let mut runtime = Runtime::new(scene(0.)).unwrap();
    let bounds = Size::new(800., 600.);
    frame(&mut runtime, bounds);
    let contents = Key::from("one pixel popup");
    let element = runtime.tree().element_with_key(&contents).unwrap();
    pointer(&mut runtime, Offset::new(0.5, 0.5));
    assert_eq!(hits.get(), 1);
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(50.))
        .unwrap();
    frame(&mut runtime, bounds);
    assert_eq!(runtime.tree().element_with_key(&contents), Some(element));
    let geometry = runtime.tree().element_bounds(element).unwrap();
    assert_eq!(geometry.origin, Offset::new(50., 50.));
    assert_eq!(geometry.size, Size::new(1., 1.));
    for outside in [
        Offset::new(0.5, 0.5),
        Offset::new(49.999, 50.5),
        Offset::new(51., 50.5),
        Offset::new(50.5, 51.),
    ] {
        pointer(&mut runtime, outside);
        assert_eq!(hits.get(), 1, "outside {outside:?}");
    }
    pointer(&mut runtime, Offset::new(50.5, 50.5));
    assert_eq!(hits.get(), 2);
    pointer(&mut runtime, Offset::new(50., 50.));
    assert_eq!(hits.get(), 3);
}

#[test]
fn inverting_two_live_global_keyed_portals_reorders_distinct_paint_markers() {
    check_keyed_inversion(
        incular_widgets::TransientPresentation::Overlay,
        false,
        [1, 3, 2, 4],
        2,
    );
}

#[test]
fn native_auto_presentation_keeps_its_parent_popup_order() {
    check_keyed_inversion(
        incular_widgets::TransientPresentation::Auto,
        false,
        [1, 2, 3, 4],
        3,
    );
}

#[test]
fn an_explicit_nested_overlay_host_keeps_a_separate_paint_scope() {
    check_keyed_inversion(
        incular_widgets::TransientPresentation::Overlay,
        true,
        [1, 2, 3, 4],
        3,
    );
}

fn check_keyed_inversion(
    presentation: incular_widgets::TransientPresentation,
    nested_host: bool,
    after: [usize; 4],
    after_hit: usize,
) {
    use incular_widgets::{GlobalKey, OverlayHost};

    const MARKERS: [Color; 4] = [
        Color::rgba(210, 30, 40, 255),
        Color::rgba(30, 160, 50, 255),
        Color::rgba(35, 55, 215, 255),
        Color::rgba(158, 110, 35, 255),
    ];
    let controllers = std::array::from_fn::<_, 4, _>(|_| {
        let controller = OverlayPortalController::new();
        controller.show();
        controller
    });
    let keys = [GlobalKey::new(), GlobalKey::new()];
    let blank = || Widget::from(SizedBox::square(8.));
    let hits = Rc::new(RefCell::new(Vec::new()));
    let marker = |index: usize| {
        let box_ = Widget::box_(Size::new(20., 20.), MARKERS[index]);
        let key = Key::Value(900 + index as u64);
        if index == 1 || index == 2 {
            Widget::from(GestureDetector::new(box_).on_tap({
                let hits = hits.clone();
                move || hits.borrow_mut().push(index + 1)
            }))
            .with_key(key)
        } else {
            box_.with_key(key)
        }
    };
    let portal = |index: usize, child: Widget, popup: Widget| {
        Widget::from(
            OverlayPortal::new(child)
                .controller(controllers[index].clone())
                .presentation(presentation)
                .anchor_point(Offset::new([5., 32., 32., 80.][index], 25.))
                .overlay_child(popup),
        )
    };
    let scene = |swapped| {
        let (outer, inner) = if swapped { (2, 1) } else { (1, 2) };
        let inner_body = portal(inner, marker(1), marker(2)).with_key(keys[inner - 1]);
        let inner_body = if nested_host {
            OverlayHost::new(inner_body).into()
        } else {
            inner_body
        };
        let nested = portal(outer, blank(), inner_body).with_key(keys[outer - 1]);
        Widget::from(Column::new([
            portal(0, blank(), marker(0)),
            nested,
            portal(3, blank(), marker(3)),
        ]))
    };
    let labels = |list: DisplayList| {
        list.expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { color, .. } => {
                    MARKERS.iter().position(|x| x == color).map(|i| i + 1)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let bounds = Size::new(200., 200.);
    let mut runtime = Runtime::new(scene(false)).unwrap();
    let overlap = |runtime: &Runtime| {
        let rect = |i| {
            let id = runtime.tree().element_with_key(&Key::Value(i)).unwrap();
            runtime.tree().element_bounds(id).unwrap()
        };
        let overlap = rect(901).intersection(rect(902)).unwrap();
        assert!(overlap.size.width > 0. && overlap.size.height > 0.);
        overlap.origin + Offset::new(overlap.size.width / 2., overlap.size.height / 2.)
    };
    assert_eq!(labels(frame(&mut runtime, bounds)), [1, 2, 3, 4]);
    let point = overlap(&runtime);
    pointer(&mut runtime, point);
    assert_eq!(*hits.borrow(), [3]);
    let ids = keys.map(|key| runtime.tree().element_with_key(&key.into()).unwrap());
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(true))
        .unwrap();
    assert_eq!(labels(frame(&mut runtime, bounds)), after);
    let point = overlap(&runtime);
    pointer(&mut runtime, point);
    assert_eq!(*hits.borrow(), [3, after_hit]);
    assert_eq!(
        keys.map(|key| runtime.tree().element_with_key(&key.into()).unwrap()),
        ids
    );
}
