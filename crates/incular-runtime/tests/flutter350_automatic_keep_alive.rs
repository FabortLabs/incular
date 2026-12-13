//! AutomaticKeepAlive requests travel from mounted descendants to the
//! sliver's cache. They are independent of the retained row's build.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerPhase, PointerSampleMetadata, Size,
    time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    AutomaticKeepAlive, Builder, Directionality, GridView, KeepAliveHandle, KeepAliveNotification,
    ListView, NotificationDispatcher, ScrollController, Semantics, SliverGridDelegate, Widget,
    internal::{Key, PointerDeviceKind},
};

#[derive(Clone, Copy, Debug)]
enum ScrollKind {
    FixedList,
    NaturalList,
    Grid,
}

fn assert_parked(runtime: &Runtime, key: &Key, id: incular_widgets::internal::ElementId) {
    assert_eq!(runtime.tree().element_with_key(key), Some(id));
    assert!(
        !runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| { node.label.as_deref() == Some("retained row") })
    );
}

#[test]
fn a_row_survives_until_the_last_descendant_handle_is_released() {
    for kind in [
        ScrollKind::FixedList,
        ScrollKind::NaturalList,
        ScrollKind::Grid,
    ] {
        let controller = ScrollController::new();
        let source = Rc::new(RefCell::new(None));
        let row_key = Key::from("retained child");
        let row = {
            let source = source.clone();
            let row_key = row_key.clone();
            move |index| {
                let box_ = Widget::box_(Size::new(50., 40.), Color::WHITE);
                if index != 0 {
                    return box_;
                }
                let origin = Builder::new({
                    let source = source.clone();
                    move |context| {
                        *source.borrow_mut() = Some(NotificationDispatcher::of(context));
                        Semantics::new(box_.clone())
                            .container(true)
                            .label("retained row")
                            .into()
                    }
                });
                AutomaticKeepAlive::new(Widget::from(origin).with_key(row_key.clone())).into()
            }
        };
        let scroll: Widget = match kind {
            ScrollKind::Grid => GridView::builder(
                30,
                SliverGridDelegate::fixed_cross_axis_count(2).main_axis_extent(40.),
                row,
            )
            .controller(controller.clone())
            .cache_extent(0.)
            .into(),
            _ => {
                let list = ListView::builder(30, row)
                    .controller(controller.clone())
                    .cache_extent(0.);
                if matches!(kind, ScrollKind::FixedList) {
                    list.item_extent(40.).into()
                } else {
                    list.into()
                }
            }
        };
        let bounds = Constraints::tight(Size::new(100., 120.));
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, scroll).into()).unwrap();
        runtime.run_frame(bounds).unwrap();
        let id = runtime
            .tree()
            .element_with_key(&row_key)
            .expect("initial row");
        let source = source
            .borrow()
            .clone()
            .expect("mounted notification sender");
        let first = KeepAliveHandle::new();
        assert!(!source.dispatch(&KeepAliveNotification::new(first.clone())));
        assert!(
            first.has_listeners(),
            "{kind:?}: dispatch reached its mounted ancestor"
        );

        // Request and scroll before the next frame, not one frame apart.
        assert!(controller.jump_to(320.));
        runtime.run_frame(bounds).unwrap();
        assert_parked(&runtime, &row_key, id);

        let second = KeepAliveHandle::new();
        assert!(!source.dispatch(&KeepAliveNotification::new(second.clone())));
        assert!(second.has_listeners());
        first.release();
        runtime.run_frame(bounds).unwrap();
        assert!(!first.has_listeners());
        assert_parked(&runtime, &row_key, id);

        second.release();
        runtime.run_frame(bounds).unwrap();
        assert!(!second.has_listeners());
        assert!(
            !runtime.tree().element_exists(id),
            "{kind:?}: disposed without scrolling"
        );
        assert_eq!(controller.offset(), 320.);

        let stale = KeepAliveHandle::new();
        source.dispatch(&KeepAliveNotification::new(stale.clone()));
        assert!(
            !stale.has_listeners(),
            "old sender cannot revive an unmounted row"
        );
        assert!(controller.jump_to(0.));
        runtime.run_frame(bounds).unwrap();
        assert_ne!(runtime.tree().element_with_key(&row_key), Some(id));
    }
}

fn drag(runtime: &mut Runtime, bounds: Constraints, time: &mut Instant, pointer: u64, dy: f32) {
    for (phase, y) in [
        (PointerPhase::Down, 300.),
        (PointerPhase::Move, 300. + dy.signum() * 20.),
        (PointerPhase::Move, 300. + dy),
        (PointerPhase::Up, 300. + dy),
    ] {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer,
                device: 0,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::EMPTY,
                phase,
                position: Offset::new(400., y),
            },
            *time,
        );
    }
    *time += Duration::from_millis(16);
    runtime.run_frame_at(bounds, *time).unwrap();
}

#[test]
fn flutter_original_double_keep_alive_holds_the_whole_row() {
    use incular_widgets::{SizedBox, Stack};

    let origins: [_; 2] = std::array::from_fn(|_| Rc::new(RefCell::new(None)));
    let leaves = origins.iter().enumerate().map(|(index, origin)| {
        let origin = origin.clone();
        let leaf = Builder::new(move |context| {
            *origin.borrow_mut() = Some(NotificationDispatcher::of(context));
            Semantics::new(Widget::box_(Size::new(800., 400.), Color::WHITE))
                .container(true)
                .label(format!("leaf {index}"))
                .into()
        });
        Widget::from(leaf).with_key(index as u64)
    });
    let rows = [
        AutomaticKeepAlive::new(SizedBox::new().height(400.).child(Stack::new(leaves))),
        AutomaticKeepAlive::new(Widget::from(SizedBox::new().height(400.)).with_key(2_u64)),
        AutomaticKeepAlive::new(Widget::from(SizedBox::new().height(400.)).with_key(3_u64)),
    ];
    let scroll = ListView::new(rows)
        .cache_extent(0.)
        .add_automatic_keep_alives(false);
    let bounds = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, scroll).into()).unwrap();
    let mut time = Instant::now();
    let check = |runtime: &Runtime, expected: [bool; 4], first_row_visible| {
        assert_eq!(
            std::array::from_fn(|index| runtime
                .tree()
                .element_with_key(&Key::from(index as u64))
                .is_some()),
            expected,
        );
        for label in ["leaf 0", "leaf 1"] {
            assert_eq!(
                runtime
                    .tree()
                    .semantics()
                    .iter()
                    .any(|(_, node)| node.label.as_deref() == Some(label)),
                first_row_visible,
            );
        }
    };
    runtime.run_frame_at(bounds, time).unwrap();
    check(&runtime, [true, true, true, false], true);
    drag(&mut runtime, bounds, &mut time, 1, -1000.);
    check(&runtime, [false, false, true, true], false);
    drag(&mut runtime, bounds, &mut time, 2, 1000.);
    check(&runtime, [true, true, true, false], true);
    let identities = std::array::from_fn::<_, 2, _>(|index| {
        runtime
            .tree()
            .element_with_key(&Key::from(index as u64))
            .unwrap()
    });
    let handle = |index: usize| {
        let handle = KeepAliveHandle::new();
        let origin = origins[index].borrow();
        assert!(
            !origin
                .as_ref()
                .unwrap()
                .dispatch(&KeepAliveNotification::new(handle.clone()))
        );
        assert!(handle.has_listeners());
        handle
    };
    let first = handle(0);
    drag(&mut runtime, bounds, &mut time, 3, -1000.);
    check(&runtime, [true, true, true, true], false);
    assert!(
        identities
            .iter()
            .all(|&id| runtime.tree().element_exists(id))
    );

    let second = handle(1);
    time += Duration::from_millis(16);
    runtime.run_frame_at(bounds, time).unwrap();
    check(&runtime, [true, true, true, true], false);

    first.release();
    time += Duration::from_millis(16);
    runtime.run_frame_at(bounds, time).unwrap();
    check(&runtime, [true, true, true, true], false);

    second.release();
    time += Duration::from_millis(16);
    runtime.run_frame_at(bounds, time).unwrap();
    check(&runtime, [false, false, true, true], false);
}

fn compare_original_grid_or_list(kind: ScrollKind, implied: bool) {
    use incular_widgets::GlobalKey;

    let origin = Rc::new(RefCell::new(None));
    let keys = [(); 100].map(|_| GlobalKey::new());
    let rows: Vec<_> = keys
        .iter()
        .enumerate()
        .map(|(index, &key)| {
            let origin = origin.clone();
            let element = Builder::new(move |context| {
                if index == 60 {
                    *origin.borrow_mut() = Some(NotificationDispatcher::of(context));
                }
                let height = if matches!(kind, ScrollKind::Grid) {
                    24.6
                } else {
                    12.3
                };
                let child = Widget::box_(Size::new(100., height), Color::WHITE);
                if index == 60 {
                    Semantics::new(child)
                        .container(true)
                        .label("retained row")
                        .into()
                } else {
                    child
                }
            });
            let leaf = Widget::from(element).with_key(key);
            if implied {
                leaf
            } else {
                AutomaticKeepAlive::new(leaf).into()
            }
        })
        .collect();
    let scroll: Widget = match kind {
        ScrollKind::Grid => GridView::new(
            SliverGridDelegate::fixed_cross_axis_count(2).child_aspect_ratio(400. / 24.6),
            rows,
        )
        .add_automatic_keep_alives(implied)
        .cache_extent(0.)
        .into(),
        _ => {
            let list = ListView::new(rows)
                .add_automatic_keep_alives(implied)
                .cache_extent(0.);
            if matches!(kind, ScrollKind::FixedList) {
                list.item_extent(12.3).into()
            } else {
                list.into()
            }
        }
    };
    let bounds = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, scroll).into()).unwrap();
    let mut time = Instant::now();
    let get =
        |runtime: &Runtime, index: usize| runtime.tree().element_with_key(&Key::from(keys[index]));
    let check = |runtime: &Runtime, present: &[usize], missing: &[usize]| {
        for &index in present {
            assert!(
                get(runtime, index).is_some(),
                "{kind:?} implied={implied}: missing {index}"
            );
        }
        for &index in missing {
            assert!(
                get(runtime, index).is_none(),
                "{kind:?} implied={implied}: unexpected {index}"
            );
        }
    };
    runtime.run_frame_at(bounds, time).unwrap();
    check(&runtime, &[3, 30], &[59, 60, 61, 90]);
    drag(&mut runtime, bounds, &mut time, 1, -300.);
    check(&runtime, &[30, 59, 60, 61], &[3, 90]);

    let id = get(&runtime, 60).unwrap();
    let handle = KeepAliveHandle::new();
    assert!(
        !origin
            .borrow()
            .as_ref()
            .unwrap()
            .dispatch(&KeepAliveNotification::new(handle.clone()))
    );
    assert!(handle.has_listeners());
    drag(&mut runtime, bounds, &mut time, 2, 300.);
    check(&runtime, &[3, 30, 60], &[59, 61, 90]);
    assert_parked(&runtime, &Key::from(keys[60]), id);

    handle.release();
    time += Duration::from_millis(16);
    runtime.run_frame_at(bounds, time).unwrap();
    check(&runtime, &[3, 30], &[59, 60, 61, 90]);
}

#[test]
fn flutter_original_fixed_list_explicit_and_implied_automatic_keep_alive() {
    for implied in [false, true] {
        compare_original_grid_or_list(ScrollKind::FixedList, implied);
    }
}

#[test]
fn flutter_original_variable_list_explicit_and_implied_automatic_keep_alive() {
    for implied in [false, true] {
        compare_original_grid_or_list(ScrollKind::NaturalList, implied);
    }
}

#[test]
fn flutter_original_grid_explicit_and_implied_automatic_keep_alive() {
    for implied in [false, true] {
        compare_original_grid_or_list(ScrollKind::Grid, implied);
    }
}

#[test]
fn flutter_original_implied_list_listener_detaches_when_called() {
    for enabled in [true, false] {
        let source = Rc::new(RefCell::new(None));
        let leaf = Builder::new({
            let source = source.clone();
            move |context| {
                *source.borrow_mut() = Some(NotificationDispatcher::of(context));
                Widget::box_(Size::new(50., 40.), Color::WHITE)
            }
        });
        let view = ListView::builder(1, move |_| Widget::from(leaf.clone()))
            .add_automatic_keep_alives(enabled);
        let bounds = Constraints::tight(Size::new(100., 100.));
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
        runtime.run_frame(bounds).unwrap();
        let handle = KeepAliveHandle::new();
        assert!(!handle.has_listeners());
        source
            .borrow()
            .as_ref()
            .unwrap()
            .dispatch(&KeepAliveNotification::new(handle.clone()));
        assert_eq!(handle.has_listeners(), enabled);
        handle.release();
        assert!(!handle.has_listeners());
    }
}

#[test]
fn flutter_original_initial_build_can_request_keep_alive_before_scroll() {
    use incular_core::DragStartBehavior;
    use incular_widgets::{GlobalKey, SizedBox, Text};

    let controller = ScrollController::new();
    let key = GlobalKey::new();
    let handle = KeepAliveHandle::new();
    let keep = handle.clone();
    let list = ListView::builder(50, move |index| {
        if index == 0 {
            let keep = keep.clone();
            return Widget::from(Builder::new(move |context| {
                KeepAliveNotification::new(keep.clone()).dispatch(context);
                let text =
                    Widget::from(Text::new("keep me alive")).with_key("retained first label");
                SizedBox::new().height(48.).child(text).into()
            }))
            .with_key(key);
        }
        SizedBox::new()
            .height(44.)
            .child(Text::new(format!("FooBar {index}")))
            .into()
    })
    .controller(controller.clone())
    .drag_start_behavior(DragStartBehavior::Down);
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, list).into()).unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    let mut time = Instant::now();
    let semantics_has = |runtime: &Runtime, label: &str| {
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(label))
    };
    assert!(!handle.has_listeners());
    runtime.run_frame_at(bounds, time).unwrap();
    let id = runtime.tree().element_with_key(&Key::from(key)).unwrap();
    let label_key = Key::from("retained first label");
    let label = runtime.tree().element_with_key(&label_key).unwrap();
    assert!(handle.has_listeners());
    for label in ["keep me alive", "FooBar 1", "FooBar 2"] {
        assert!(semantics_has(&runtime, label), "{label}");
    }
    drag(&mut runtime, bounds, &mut time, 1, -1000.);
    assert_eq!(runtime.tree().element_with_key(&Key::from(key)), Some(id));
    assert_eq!(runtime.tree().element_with_key(&label_key), Some(label));
    assert!(handle.has_listeners());
    for label in ["keep me alive", "FooBar 1", "FooBar 2"] {
        assert!(!semantics_has(&runtime, label), "{label}");
    }
}

#[test]
fn flutter_original_initial_keep_alive_survives_a_jump_past_many_rows() {
    use incular_widgets::{GlobalKey, SizedBox, Text};
    const COUNT: usize = 250;
    let keys = Rc::new([(); COUNT].map(|_| GlobalKey::new()));
    let controller = ScrollController::new();
    let list = ListView::builder(COUNT, {
        let keys = keys.clone();
        move |index| {
            let child: Widget = if index.is_multiple_of(2) {
                let handle = KeepAliveHandle::new();
                Builder::new(move |context| {
                    KeepAliveNotification::new(handle.clone()).dispatch(context);
                    SizedBox::new()
                        .height(48.)
                        .child(Text::new("keep me alive"))
                        .into()
                })
                .into()
            } else {
                SizedBox::new()
                    .height(44.)
                    .child(Text::new(format!("FooBar {index}")))
                    .into()
            };
            child.with_key(keys[index])
        }
    })
    .controller(controller.clone());
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, list).into()).unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    let retained =
        |runtime: &Runtime, index: usize| runtime.tree().element_with_key(&Key::from(keys[index]));
    let visible = |runtime: &Runtime, index: usize| {
        retained(runtime, index)
            .and_then(|id| runtime.tree().element_bounds(id))
            .is_some_and(|rect| rect.origin.y < 600. && rect.origin.y + rect.size.height > 0.)
    };
    runtime.run_frame(bounds).unwrap();
    assert_eq!(
        (0..COUNT)
            .step_by(2)
            .filter(|&index| visible(&runtime, index))
            .count(),
        7,
    );
    assert!(visible(&runtime, 1));
    assert!(visible(&runtime, 3));
    let first = retained(&runtime, 0).unwrap();

    assert!(controller.jump_to(3025.));
    runtime.run_frame(bounds).unwrap();
    assert_eq!(retained(&runtime, 0), Some(first));
    assert_eq!(
        (0..COUNT)
            .step_by(2)
            .filter(|&index| retained(&runtime, index).is_some())
            .count(),
        23,
    );
    assert!(!visible(&runtime, 1));
    assert!(!visible(&runtime, 3));
    assert!(visible(&runtime, 73));
}

#[test]
fn flutter_original_global_key_moves_the_request_between_parked_rows() {
    use incular_widgets::{
        AutomaticKeepAliveClient, AutomaticKeepAliveClientController, GlobalKey,
        NotificationListener, SizedBox, Stack,
    };

    for nested_listener in [false, true] {
        let keys = [(); 6].map(|_| GlobalKey::new());
        let clients = [(); 6].map(|_| AutomaticKeepAliveClientController::default());
        let controller = ScrollController::new();
        let scene = |rows: [&[usize]; 3]| {
            let children = rows.map(|row| {
                let children = row.iter().map(|&index| {
                    let leaf = Semantics::new(Widget::box_(Size::new(800., 400.), Color::WHITE))
                        .container(true)
                        .label(format!("leaf {index}"));
                    let client =
                        Widget::from(AutomaticKeepAliveClient::new(clients[index].clone(), leaf));
                    let widget = if nested_listener {
                        NotificationListener::new(client)
                            .on(|_: &KeepAliveNotification| false)
                            .into()
                    } else {
                        client
                    };
                    widget.with_key(keys[index])
                });
                AutomaticKeepAlive::new(SizedBox::new().height(400.).child(Stack::new(children)))
            });
            let list = ListView::new(children)
                .cache_extent(0.)
                .controller(controller.clone())
                .add_automatic_keep_alives(false);
            Widget::from(Directionality::new(TextDirection::Ltr, list))
        };
        let bounds = Constraints::tight(Size::new(800., 600.));
        let mut runtime = Runtime::new(scene([&[0, 1], &[2, 3], &[4, 5]])).unwrap();
        let mut time = Instant::now();
        let get = |runtime: &Runtime, index: usize| {
            runtime.tree().element_with_key(&Key::from(keys[index]))
        };
        let check = |runtime: &Runtime, present: &[usize], visible: &[usize]| {
            for index in 0..6 {
                assert_eq!(
                    get(runtime, index).is_some(),
                    present.contains(&index),
                    "mount: leaf={index}, offset={}, nested={nested_listener}",
                    controller.offset()
                );
                let label = format!("leaf {index}");
                assert_eq!(
                    runtime
                        .tree()
                        .semantics()
                        .iter()
                        .any(|(_, node)| node.label.as_deref() == Some(label.as_str())),
                    visible.contains(&index),
                    "visible: leaf={index}, offset={}, nested={nested_listener}",
                    controller.offset()
                );
            }
        };
        runtime.run_frame_at(bounds, time).unwrap();
        check(&runtime, &[0, 1, 2, 3], &[0, 1, 2, 3]);
        let moved = get(&runtime, 0).unwrap();
        clients[0].set_want_keep_alive(true);
        drag(&mut runtime, bounds, &mut time, 1, -1000.);
        check(&runtime, &[0, 1, 2, 3, 4, 5], &[2, 3, 4, 5]);

        let root = runtime.tree().root().unwrap();
        runtime
            .schedule_update(root, scene([&[1], &[2, 3], &[4, 5, 0]]))
            .unwrap();
        for _ in 0..2 {
            time += Duration::from_millis(16);
            runtime.run_frame_at(bounds, time).unwrap();
        }
        check(&runtime, &[0, 2, 3, 4, 5], &[0, 2, 3, 4, 5]);
        assert_eq!(get(&runtime, 0), Some(moved));

        drag(&mut runtime, bounds, &mut time, 2, 1000.);
        check(&runtime, &[0, 1, 2, 3, 4, 5], &[1, 2, 3]);
        clients[0].set_want_keep_alive(false);
        time += Duration::from_millis(16);
        runtime.run_frame_at(bounds, time).unwrap();
        check(&runtime, &[1, 2, 3], &[1, 2, 3]);

        runtime
            .schedule_update(root, scene([&[1, 2], &[], &[3, 4, 5, 0]]))
            .unwrap();
        for _ in 0..2 {
            time += Duration::from_millis(16);
            runtime.run_frame_at(bounds, time).unwrap();
        }
        check(&runtime, &[1, 2], &[1, 2]);
    }
}

#[test]
fn a_custom_render_sliver_can_park_and_release_its_own_keep_alive_child() {
    use incular_config::Axis;
    use incular_rendering::PaintCommand;
    use incular_scroll::{SliverConstraints, SliverGeometry};
    use incular_widgets::{
        CustomScrollView, Sliver, SliverKeepAliveSource,
        internal::{
            RenderSliver, SliverChildId, SliverChildLayout, SliverChildPlacement, SliverLayout,
            SliverScrollDependency,
        },
    };

    const ROW: SliverChildId = SliverChildId(1);
    const MARKER: Color = Color::rgba(22, 82, 143, 255);

    struct Custom {
        child: Widget,
        requests: Rc<RefCell<Vec<bool>>>,
    }

    struct Retained {
        child: Widget,
        requests: Rc<RefCell<Vec<bool>>>,
        keep_alive: bool,
        revision: u64,
    }

    impl Sliver for Custom {
        fn build(&self, _: &ScrollController) -> Widget {
            self.child.clone()
        }

        fn create_render_sliver(
            &self,
            _: &ScrollController,
            axis: Axis,
            reverse: bool,
        ) -> Box<dyn RenderSliver> {
            assert_eq!(axis, Axis::Vertical);
            assert!(!reverse);
            Box::new(Retained {
                child: self.child.clone(),
                requests: self.requests.clone(),
                keep_alive: false,
                revision: 0,
            })
        }
    }

    impl RenderSliver for Retained {
        fn perform_layout(&mut self, limits: SliverConstraints) -> SliverLayout {
            let placement = if limits.scroll_offset < 40. {
                Some(SliverChildPlacement::Flow)
            } else if self.keep_alive {
                Some(SliverChildPlacement::Parked)
            } else {
                None
            };
            let children = placement
                .map(|placement| SliverChildLayout {
                    id: ROW,
                    widget: self.child.clone(),
                    semantic_index: Some(0),
                    offset: 0.,
                    cross_offset: 0.,
                    constraints: Constraints::tight(Size::new(limits.cross_axis_extent, 40.)),
                    extent: 40.,
                    placement,
                })
                .into_iter()
                .collect();
            SliverLayout {
                geometry: SliverGeometry::from_scroll_extent(limits, 1000.),
                children,
                absorbed_overlap: 0.,
            }
        }

        fn scroll_layout_dependency(&self) -> SliverScrollDependency {
            SliverScrollDependency::ScrollOffset
        }

        fn revision(&self) -> u64 {
            self.revision
        }

        fn update_child_retention(
            &mut self,
            child: SliverChildId,
            grid_tile: Option<usize>,
            source: SliverKeepAliveSource,
            keep_alive: bool,
        ) -> bool {
            assert_eq!(child, ROW);
            assert_eq!(grid_tile, None);
            if source != SliverKeepAliveSource::Automatic || self.keep_alive == keep_alive {
                return false;
            }
            self.keep_alive = keep_alive;
            self.requests.borrow_mut().push(keep_alive);
            self.revision += 1;
            true
        }
    }

    let sender = Rc::new(RefCell::new(None));
    let key = Key::from("custom-sliver-kept");
    let row = Widget::from(Builder::new({
        let sender = sender.clone();
        move |context| {
            sender.replace(Some(NotificationDispatcher::of(context)));
            Semantics::new(Widget::box_(Size::new(60., 40.), MARKER))
                .container(true)
                .label("retained row")
                .into()
        }
    }))
    .with_key(key.clone());
    let requests = Rc::new(RefCell::new(Vec::new()));
    let sliver = Custom {
        child: AutomaticKeepAlive::new(row).into(),
        requests: requests.clone(),
    };
    let controller = ScrollController::new();
    let scene = CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>])
        .controller(controller.clone())
        .cache_extent(0.);
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, scene).into()).unwrap();
    let bounds = Constraints::tight(Size::new(100., 120.));
    let paints_row = |runtime: &mut Runtime| {
        runtime.run_frame(bounds).unwrap().0.expanded().commands().iter().any(|command| {
            matches!(command, PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. } if *color == MARKER)
        })
    };
    assert!(paints_row(&mut runtime));
    let element = runtime.tree().element_with_key(&key).unwrap();
    let render = runtime.tree().render_id(element);
    let handle = KeepAliveHandle::new();
    let sender = sender.borrow().clone().unwrap();
    sender.dispatch(&KeepAliveNotification::new(handle.clone()));
    assert!(controller.jump_to(320.));
    assert!(!paints_row(&mut runtime));
    assert_eq!(*requests.borrow(), [true]);
    assert_parked(&runtime, &key, element);
    assert_eq!(runtime.tree().render_id(element), render);

    handle.release();
    assert!(!paints_row(&mut runtime));
    assert_eq!(*requests.borrow(), [true, false]);
    assert!(!runtime.tree().element_exists(element));
    assert_eq!(controller.offset(), 320.);
}

#[test]
fn sliver_opacity_wrappers_keep_a_requested_row_and_release_it_while_parked() {
    use incular_animation::AnimationController;
    use incular_widgets::{
        CustomScrollView, Sliver, SliverAnimatedOpacity, SliverFadeTransition,
        SliverFixedExtentList, SliverOpacity,
    };

    for kind in ["static", "transition", "implicit"] {
        let scroll = ScrollController::new();
        let source = Rc::new(RefCell::new(None));
        let key = Key::from("opacity retention row");
        let list = SliverFixedExtentList::new(30, 40., {
            let source = source.clone();
            let key = key.clone();
            move |index| {
                if index != 0 {
                    return Widget::box_(Size::new(50., 40.), Color::WHITE);
                }
                let source = source.clone();
                let marker = Builder::new(move |context| {
                    *source.borrow_mut() = Some(NotificationDispatcher::of(context));
                    Semantics::new(Widget::box_(Size::new(50., 40.), Color::WHITE))
                        .container(true)
                        .label("retained row")
                        .into()
                });
                AutomaticKeepAlive::new(Widget::from(marker).with_key(key.clone())).into()
            }
        });
        let sliver: Box<dyn Sliver> = match kind {
            "static" => Box::new(SliverOpacity::new(0.5, list)),
            "transition" => {
                let alpha = AnimationController::new(Duration::from_millis(100));
                alpha.set_value(0.5);
                Box::new(SliverFadeTransition::from_animation(alpha, list))
            }
            _ => Box::new(SliverAnimatedOpacity::new(
                0.5,
                Duration::from_millis(100),
                list,
            )),
        };
        let view = CustomScrollView::new([sliver])
            .controller(scroll.clone())
            .cache_extent(0.);
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
        let bounds = Constraints::tight(Size::new(100., 120.));
        runtime.run_frame(bounds).unwrap();
        let original = runtime.tree().element_with_key(&key).unwrap();
        let handle = KeepAliveHandle::new();
        source
            .borrow()
            .as_ref()
            .unwrap()
            .dispatch(&KeepAliveNotification::new(handle.clone()));
        assert!(handle.has_listeners());

        assert!(scroll.jump_to(320.));
        runtime.run_frame(bounds).unwrap();
        assert_eq!(
            runtime.tree().element_with_key(&key),
            Some(original),
            "{kind}"
        );
        assert_parked(&runtime, &key, original);
        assert!(scroll.jump_to(0.));
        runtime.run_frame(bounds).unwrap();
        assert_eq!(runtime.tree().element_with_key(&key), Some(original));

        assert!(scroll.jump_to(320.));
        runtime.run_frame(bounds).unwrap();
        handle.release();
        runtime.run_frame(bounds).unwrap();
        assert!(!runtime.tree().element_exists(original), "{kind}");
        assert_eq!(scroll.offset(), 320.);
        assert!(scroll.jump_to(0.));
        runtime.run_frame(bounds).unwrap();
        assert_ne!(runtime.tree().element_with_key(&key), Some(original));
    }
}
