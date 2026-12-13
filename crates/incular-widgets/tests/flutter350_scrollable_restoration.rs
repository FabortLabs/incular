//! Exact offset and visible-row restoration from Flutter 3.50.
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Instant};

use incular_config::{Constraints, TextDirection};
use incular_core::{RestorationBackend, RestorationKey, RestorationScope, Size};
use incular_scroll::ScrollController;
use incular_widgets::{
    CustomScrollView, Directionality, SizedBox, Sliver, SliverList, Text,
    UnmanagedRestorationScope, Widget,
    internal::{Key, WidgetTree},
};
use serde_json::Value;

const VIEW: Size = Size {
    width: 50.,
    height: 100.,
};
const FIRST_TILE: u64 = 584_000;

#[derive(Default)]
struct Store(RefCell<HashMap<Vec<RestorationKey>, Value>>);

impl RestorationBackend for Store {
    fn read_value(&self, path: &[RestorationKey]) -> Option<Value> {
        self.0.borrow().get(path).cloned()
    }
    fn write_value(&self, path: &[RestorationKey], value: Value) {
        self.0.borrow_mut().insert(path.to_vec(), value);
    }
    fn remove_value(&self, path: &[RestorationKey]) {
        self.0.borrow_mut().remove(path);
    }
}

impl Store {
    fn checkpoint(&self) -> Rc<Self> {
        Rc::new(Self(RefCell::new(self.0.borrow().clone())))
    }

    fn offset(&self, id: &str) -> Option<f64> {
        self.read_value(&[
            RestorationKey::new(id).unwrap(),
            RestorationKey::new("offset").unwrap(),
        ])?
        .get("offset")?
        .as_f64()
    }
}

fn tile(index: usize) -> Widget {
    SizedBox::new()
        .height(50.)
        .child(
            Widget::from(Text::new(format!("Tile {index}")))
                .with_key(Key::Value(FIRST_TILE + index as u64)),
        )
        .into()
}

fn scroll(position: &ScrollController) -> Widget {
    CustomScrollView::new([Box::new(SliverList::builder(50, tile)) as Box<dyn Sliver>])
        .controller(position.clone())
        .cache_extent(0.)
        .restoration_id("list")
        .into()
}

fn scene(store: Rc<Store>, child: Widget) -> Widget {
    UnmanagedRestorationScope::with_scope(
        RestorationScope::root(store),
        Directionality::new(TextDirection::Ltr, child),
    )
    .into()
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
}

fn check(tree: &WidgetTree, position: &ScrollController, offset: f32, expected: &[u64]) {
    assert_eq!(position.offset(), offset);
    assert_eq!(visible_tiles(tree), expected, "offset={offset}");
    for &index in expected {
        let tile = tree
            .element_with_key(&Key::Value(FIRST_TILE + index))
            .unwrap();
        assert_eq!(
            tree.element_bounds(tile).unwrap().origin.y,
            index as f32 * 50. - offset
        );
    }
}

fn visible_tiles(tree: &WidgetTree) -> Vec<u64> {
    (0..50)
        .filter(|n| {
            tree.element_with_key(&Key::Value(FIRST_TILE + n))
                .and_then(|element| tree.element_bounds(element))
                .is_some_and(|rect| {
                    rect.origin.y < VIEW.height && rect.origin.y + rect.size.height > 0.
                })
        })
        .collect()
}

fn check_round_trip(id: &str, make: impl Fn(&ScrollController) -> Widget) {
    let storage = Rc::new(Store::default());
    let position = ScrollController::new();
    let view = make(&position);
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(storage.clone(), view.clone())).unwrap();
    frame(&mut tree);
    check(&tree, &position, 0., &[0, 1]);
    assert_eq!(storage.offset(id), None);

    assert!(position.jump_to(525.));
    frame(&mut tree);
    check(&tree, &position, 525., &[10, 11, 12]);
    assert_eq!(storage.offset(id), Some(525.));
    let saved = storage.checkpoint();

    {
        let reopened = ScrollController::new();
        let mut restarted = WidgetTree::new();
        restarted
            .mount(scene(saved.clone(), make(&reopened)))
            .unwrap();
        frame(&mut restarted);
        check(&restarted, &reopened, 525., &[10, 11, 12]);
    }

    assert!(position.jump_to(0.));
    frame(&mut tree);
    check(&tree, &position, 0., &[0, 1]);
    assert_eq!(storage.offset(id), Some(0.));
    tree.update(root, scene(saved.clone(), view)).unwrap();
    frame(&mut tree);
    check(&tree, &position, 525., &[10, 11, 12]);
    assert_eq!(saved.offset(id), Some(525.));
}

#[test]
fn custom_scroll_view_restores_fresh_and_mounted_positions_with_exact_visible_rows() {
    check_round_trip("list", scroll);
}

#[test]
fn static_and_lazy_list_constructors_restore_the_same_natural_rows() {
    use incular_widgets::{ListView, SliverChildListDelegate};
    for strategy in 0..3 {
        check_round_trip("list", |position| {
            let list = match strategy {
                0 => ListView::new((0..50).map(tile)),
                1 => ListView::builder_unbounded(tile),
                2 => ListView::custom(SliverChildListDelegate::new((0..50).map(tile))),
                _ => unreachable!(),
            };
            list.controller(position.clone())
                .restoration_id("list")
                .cache_extent(0.)
                .into()
        });
    }
}

#[test]
fn removing_the_viewport_stops_binding_but_keeps_the_snapshot() {
    let store = Rc::new(Store::default());
    let position = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(store.clone(), scroll(&position))).unwrap();
    frame(&mut tree);
    assert!(position.jump_to(525.));
    frame(&mut tree);
    tree.update(root, scene(store.clone(), SizedBox::shrink().into()))
        .unwrap();
    frame(&mut tree);
    assert!(!position.has_clients());
    assert!(position.jump_to(0.));
    assert_eq!(store.offset("list"), Some(525.));
}

#[test]
fn restored_snapshot_wins_over_an_implicit_controller_handoff() {
    use incular_core::Offset;

    let form = || -> Widget {
        CustomScrollView::new([Box::new(SliverList::builder(50, tile)) as Box<dyn Sliver>])
            .cache_extent(0.)
            .restoration_id("list")
            .into()
    };
    let initial = Rc::new(Store::default());
    let revised = Rc::new(Store::default());
    revised.write_value(
        &[
            RestorationKey::new("list").unwrap(),
            RestorationKey::new("offset").unwrap(),
        ],
        serde_json::json!({ "offset": 525. }),
    );
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(initial, form())).unwrap();
    frame(&mut tree);
    assert_eq!(visible_tiles(&tree), [0, 1]);
    tree.update(root, scene(revised, form())).unwrap();
    frame(&mut tree);
    assert_eq!(visible_tiles(&tree), [10, 11, 12]);
    let first = tree.element_with_key(&Key::Value(FIRST_TILE + 10)).unwrap();
    assert_eq!(
        tree.element_bounds(first).unwrap().origin,
        Offset::new(0., -25.)
    );
}
#[test]
fn separated_list_restoration_excludes_collapsed_separators_from_coordinate_spacing() {
    use incular_widgets::ListView;
    check_round_trip("list", |position| {
        ListView::separated(50, tile, |_| SizedBox::shrink())
            .controller(position.clone())
            .restoration_id("list")
            .cache_extent(0.)
            .into()
    });
}

#[test]
fn grid_constructors_restore_the_exact_rows_at_525_pixels() {
    use incular_widgets::{GridView, SliverChildListDelegate, SliverGridDelegate};

    for strategy in 0..5 {
        check_round_trip("grid", |position| {
            let spec = SliverGridDelegate::fixed_cross_axis_count(1);
            let grid = match strategy {
                0 => GridView::new(spec, (0..50).map(tile)),
                1 => GridView::builder_unbounded(spec, tile),
                2 => GridView::custom(spec, SliverChildListDelegate::new((0..50).map(tile))),
                3 => GridView::count(1, (0..50).map(tile)),
                4 => GridView::extent(50., (0..50).map(tile)),
                _ => unreachable!(),
            };
            grid.controller(position.clone())
                .restoration_id("grid")
                .cache_extent(0.)
                .into()
        });
    }
}

#[test]
fn an_uncounted_grid_finds_its_nullable_end_after_a_distant_jump() {
    use incular_widgets::{GridView, SliverGridDelegate};
    let calls = Rc::new(std::cell::Cell::new(0));
    let counter = calls.clone();
    let position = ScrollController::new();
    let widget = GridView::builder_unbounded(
        SliverGridDelegate::fixed_cross_axis_count(1),
        move |index| {
            counter.set(counter.get() + 1);
            (index < 50).then(|| tile(index))
        },
    )
    .cache_extent(0.)
    .controller(position.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, widget).into())
        .unwrap();
    frame(&mut tree);
    assert!(position.max_offset() > 100_000_000.);
    let initial = calls.get();
    assert!(position.jump_to(100_000_000.));
    frame(&mut tree);
    assert_eq!((position.offset(), position.max_offset()), (2400., 2400.));
    assert_eq!(visible_tiles(&tree), [48, 49]);
    assert!(
        calls.get() - initial < 40,
        "builder calls: {}",
        calls.get() - initial
    );
}

#[test]
fn a_single_child_restores_its_full_layout_and_negative_painted_origin() {
    use incular_core::Offset;
    use incular_widgets::{Column, SingleChildScrollView};
    let view = |position: &ScrollController| -> Widget {
        // The reference test's Ahem text is constrained to the full
        // 50px column. Keep the cross extent independent of native fonts.
        let rows = (0..50).map(|index| {
            SizedBox::new().width(50.).height(50.).child(
                Widget::from(Text::new(format!("Tile {index}")))
                    .with_key(Key::Value(FIRST_TILE + index as u64)),
            )
        });
        SingleChildScrollView::new(Column::new(rows))
            .controller(position.clone())
            .restoration_id("single")
            .into()
    };
    let check = |tree: &WidgetTree, position: &ScrollController, offset| {
        assert_eq!(position.offset(), offset);
        for index in [0, 1] {
            let element = tree
                .element_with_key(&Key::Value(FIRST_TILE + index))
                .unwrap();
            assert_eq!(
                tree.element_bounds(element).unwrap().origin,
                Offset::new(0., 50. * index as f32 - offset)
            );
        }
    };
    let store = Rc::new(Store::default());
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(store.clone(), view(&controller))).unwrap();
    frame(&mut tree);
    check(&tree, &controller, 0.);
    assert!(controller.jump_to(525.));
    frame(&mut tree);
    check(&tree, &controller, 525.);
    assert_eq!(store.offset("single"), Some(525.));
    let saved = store.checkpoint();
    let fresh = ScrollController::new();
    {
        let mut restarted = WidgetTree::new();
        restarted.mount(scene(saved.clone(), view(&fresh))).unwrap();
        frame(&mut restarted);
        check(&restarted, &fresh, 525.);
    }
    assert!(controller.jump_to(0.));
    frame(&mut tree);
    check(&tree, &controller, 0.);
    tree.update(root, scene(saved, view(&controller))).unwrap();
    frame(&mut tree);
    check(&tree, &controller, 525.);
}

#[test]
fn an_active_drag_saves_no_snapshot_until_release_without_another_frame() {
    use incular_core::{Offset, PointerDeviceKind, PointerPhase};
    use incular_gestures::PointerEvent;
    use incular_scroll::ScrollPhysics;
    use incular_widgets::ListView;

    let store = Rc::new(Store::default());
    let position = ScrollController::new();
    let widget = ListView::new((0..50).map(tile))
        .controller(position.clone())
        .physics(ScrollPhysics::CLAMPING)
        .cache_extent(0.)
        .restoration_id("list");
    let mut tree = WidgetTree::new();
    tree.mount(scene(store.clone(), widget.into())).unwrap();
    frame(&mut tree);
    check(&tree, &position, 0., &[0, 1]);
    let before = store.checkpoint();
    let at = Instant::now();
    let event = |tree: &mut WidgetTree, phase, y, after| {
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: 1,
                phase,
                position: Offset::new(25., y),
                time: at + std::time::Duration::from_millis(after),
            },
        );
    };
    event(&mut tree, PointerPhase::Down, 50., 0);
    event(&mut tree, PointerPhase::Move, -475., 0);
    frame(&mut tree);
    check(&tree, &position, 525., &[10, 11, 12]);
    assert_eq!(*store.0.borrow(), *before.0.borrow());
    event(&mut tree, PointerPhase::Up, -475., 500);
    // Do not pump another frame; the activity's End must save immediately.
    assert_eq!(store.offset("list"), Some(525.));
}

#[test]
fn page_views_restore_page_ten_on_the_same_and_a_different_width() {
    use incular_widgets::{PageController, PageView, SliverChildListDelegate};
    let at_width = |tree: &mut WidgetTree, width| {
        tree.layout(Constraints::tight(Size::new(width, VIEW.height)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
    };
    let visible_page = |tree: &WidgetTree, width| {
        (0..50)
            .filter(|&index| {
                tree.element_with_key(&Key::Value(FIRST_TILE + index))
                    .and_then(|element| tree.element_bounds(element))
                    .is_some_and(|rect| {
                        rect.origin.x < width && rect.origin.x + rect.size.width > 0.
                    })
            })
            .collect::<Vec<_>>()
    };
    for strategy in 0..3 {
        let make = |page: &PageController| -> Widget {
            let view = match strategy {
                0 => PageView::new((0..50).map(tile)),
                1 => PageView::builder_unbounded(tile),
                2 => PageView::custom(SliverChildListDelegate::new((0..50).map(tile))),
                _ => unreachable!(),
            };
            view.controller(page.clone()).restoration_id("pager").into()
        };
        let store = Rc::new(Store::default());
        let page = PageController::default();
        let view = make(&page);
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(store.clone(), view.clone())).unwrap();
        at_width(&mut tree, 50.);
        assert_eq!(visible_page(&tree, 50.), [0]);
        assert!(page.scroll_controller().jump_to(500.));
        at_width(&mut tree, 50.);
        assert_eq!(visible_page(&tree, 50.), [10]);
        assert_eq!(store.offset("pager"), Some(10.));
        let saved = store.checkpoint();
        for width in [50., 100.] {
            let reopened = PageController::default();
            let mut restarted = WidgetTree::new();
            restarted
                .mount(scene(saved.clone(), make(&reopened)))
                .unwrap();
            at_width(&mut restarted, width);
            assert_eq!(reopened.scroll_controller().offset(), width * 10.);
            assert_eq!(reopened.page(), Some(10.));
            assert_eq!(visible_page(&restarted, width), [10]);
        }
        assert!(page.scroll_controller().jump_to(0.));
        at_width(&mut tree, 50.);
        assert_eq!(visible_page(&tree, 50.), [0]);
        tree.update(root, scene(saved, view)).unwrap();
        at_width(&mut tree, 50.);
        assert_eq!(page.scroll_controller().offset(), 500.);
        assert_eq!(visible_page(&tree, 50.), [10]);
    }
}

#[test]
fn distant_uncounted_page_seek_discovers_the_exact_end_without_a_prefix_walk() {
    use incular_widgets::{PageController, PageView};
    let page = PageController::default();
    let calls = Rc::new(std::cell::Cell::new(0));
    let builder_calls = calls.clone();
    let view = PageView::builder_unbounded(move |index| {
        builder_calls.set(builder_calls.get() + 1);
        (index < 50).then(|| tile(index))
    })
    .controller(page.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, view).into())
        .unwrap();
    frame(&mut tree);
    let before = calls.get();
    assert!(page.scroll_controller().jump_to(100_000_000.));
    frame(&mut tree);
    assert_eq!(page.scroll_controller().max_offset(), 2450.);
    assert_eq!(page.page(), Some(49.));
    assert!(
        calls.get() - before < 40,
        "builder calls: {}",
        calls.get() - before
    );
}

#[test]
fn wheel_forms_restore_intermediate_pixels_without_snapping_to_an_item() {
    use incular_widgets::{ListWheelScrollView, WheelChildDelegate};
    for direct in [false, true] {
        let make = |controller: &ScrollController| -> Widget {
            let wheel = if direct {
                ListWheelScrollView::use_delegate(
                    controller.clone(),
                    50.,
                    WheelChildDelegate::children((0..50).map(tile).collect()),
                )
            } else {
                ListWheelScrollView::from_children(
                    controller.clone(),
                    50.,
                    (0..50).map(|index| {
                        Widget::from(Text::new(format!("Tile {index}")))
                            .with_key(Key::Value(FIRST_TILE + index))
                    }),
                )
            };
            wheel.restoration_id("wheel").into()
        };
        let check = |tree: &WidgetTree, controller: &ScrollController, pixels| {
            assert_eq!(controller.offset(), pixels);
            let ids = if pixels == 0. {
                [0, 1].as_slice()
            } else {
                [10, 11, 12].as_slice()
            };
            let not = if pixels != 0. {
                [0, 1].as_slice()
            } else {
                [10, 11, 12].as_slice()
            };
            for &index in ids {
                assert!(
                    tree.element_with_key(&Key::Value(FIRST_TILE + index))
                        .is_some(),
                    "missing tile {index}, pixels {pixels}, explicit delegate {direct}"
                );
            }
            for &index in not {
                assert!(
                    tree.element_with_key(&Key::Value(FIRST_TILE + index))
                        .is_none(),
                    "unexpected tile {index}, pixels {pixels}"
                );
            }
        };
        let store = Rc::new(Store::default());
        let position = ScrollController::new();
        let widget = make(&position);
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(store.clone(), widget.clone())).unwrap();
        frame(&mut tree);
        check(&tree, &position, 0.);
        assert!(position.jump_to(542.));
        frame(&mut tree);
        check(&tree, &position, 542.);
        assert_eq!(store.offset("wheel"), Some(542.));
        let saved = store.checkpoint();
        {
            let reopened = ScrollController::new();
            let mut restarted = WidgetTree::new();
            restarted
                .mount(scene(saved.clone(), make(&reopened)))
                .unwrap();
            frame(&mut restarted);
            check(&restarted, &reopened, 542.);
        }
        assert!(position.jump_to(0.));
        frame(&mut tree);
        check(&tree, &position, 0.);
        tree.update(root, scene(saved, widget)).unwrap();
        frame(&mut tree);
        check(&tree, &position, 542.);
    }
}

#[test]
fn nested_restoration_recovers_the_collapsed_header_and_body_together() {
    use incular_core::{Offset, PointerDeviceKind, PointerPhase};
    use incular_gestures::PointerEvent;
    use incular_scroll::ScrollPhysics;
    use incular_widgets::{
        ListView, NestedScrollView, SliverHeaderScrollBehavior, SliverOverlapAbsorber,
        SliverOverlapHandle, SliverPersistentHeader,
    };
    use std::time::Duration;
    const HEADER: Key = Key::Value(584_150);
    let controllers = || {
        (
            ScrollController::new(),
            ScrollController::new().with_nested_scope_participation(true),
        )
    };
    let make = |outer: &ScrollController, inner: &ScrollController| -> Widget {
        let handle = SliverOverlapHandle::new();
        let body = ListView::new((0..50).map(tile))
            .controller(inner.clone())
            .cache_extent(0.)
            .physics(ScrollPhysics::CLAMPING)
            .restoration_id("inner");
        NestedScrollView::new([], body)
            .controller(outer.clone())
            .physics(ScrollPhysics::CLAMPING)
            .restoration_id("outer")
            .header_sliver_builder(move |_, _| {
                let header = SliverPersistentHeader::with_delegate(56., 150., |_, _| {
                    Widget::from(SizedBox::expand()).with_key(HEADER)
                })
                .scroll_behavior(SliverHeaderScrollBehavior::Pinned);
                vec![Box::new(
                    SliverOverlapAbsorber::new(header).with_handle(handle.clone()),
                )]
            })
            .into()
    };
    let check = |tree: &WidgetTree, collapsed| {
        let header = tree.element_with_key(&HEADER).unwrap();
        assert_eq!(
            tree.element_bounds(header).unwrap().size.height,
            if collapsed { 56. } else { 150. }
        );
        let visible = |index| {
            tree.element_with_key(&Key::Value(FIRST_TILE + index))
                .and_then(|element| tree.element_bounds(element))
                .is_some_and(|rect| rect.origin.y < 200. && rect.origin.y + rect.size.height > 0.)
        };
        assert_eq!(visible(0), !collapsed);
        assert_eq!(visible(10), collapsed);
    };
    let frame = |tree: &mut WidgetTree, at| {
        tree.pump_scroll_flings(at, false);
        tree.layout(Constraints::tight(Size::new(50., 200.)))
            .unwrap();
        tree.update_compositor(at).unwrap();
    };
    let drag = |tree: &mut WidgetTree, at, distance: f32| {
        for (phase, dy, ms) in [
            (PointerPhase::Down, 0., 0),
            (PointerPhase::Move, distance.signum() * 20., 0),
            (PointerPhase::Move, distance, 0),
            (PointerPhase::Up, distance, 500),
        ] {
            tree.dispatch_pointer_gesture_in_window(
                0,
                1,
                PointerDeviceKind::Touch,
                PointerEvent {
                    pointer: 1,
                    phase,
                    position: Offset::new(25., 100. + dy),
                    time: at + Duration::from_millis(ms),
                },
            );
        }
        frame(tree, at + Duration::from_millis(516));
    };
    let (outer, inner) = controllers();
    let store = Rc::new(Store::default());
    let widget = make(&outer, &inner);
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(store.clone(), widget.clone())).unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    check(&tree, false);
    assert_eq!((outer.offset(), inner.offset()), (0., 0.));

    drag(&mut tree, at + Duration::from_millis(16), -500.);
    check(&tree, true);
    assert_eq!((outer.offset(), inner.offset()), (94., 406.));
    assert_eq!(
        (store.offset("outer"), store.offset("inner")),
        (Some(94.), Some(406.))
    );
    let saved = store.checkpoint();
    {
        let (outer, inner) = controllers();
        let mut restarted = WidgetTree::new();
        restarted
            .mount(scene(saved.clone(), make(&outer, &inner)))
            .unwrap();
        frame(&mut restarted, at + Duration::from_millis(540));
        check(&restarted, true);
        assert_eq!((outer.offset(), inner.offset()), (94., 406.));
    }
    drag(&mut tree, at + Duration::from_millis(560), 600.);
    check(&tree, false);
    assert_eq!((outer.offset(), inner.offset()), (0., 0.));
    tree.update(root, scene(saved, widget)).unwrap();
    frame(&mut tree, at + Duration::from_millis(1090));
    check(&tree, true);
    assert_eq!((outer.offset(), inner.offset()), (94., 406.));
}

#[test]
fn a_natural_uncounted_list_finds_its_end_without_materializing_the_prefix() {
    use incular_widgets::ListView;
    let reached = Rc::new(RefCell::new(Vec::new()));
    let calls = reached.clone();
    let controller = ScrollController::new();
    let list = ListView::builder_unbounded(move |index| {
        calls.borrow_mut().push(index);
        (index < 50).then(|| tile(index))
    })
    .controller(controller.clone())
    .cache_extent(0.);
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, list).into())
        .unwrap();
    frame(&mut tree);
    check(&tree, &controller, 0., &[0, 1]);
    assert!(controller.max_offset() > 100_000_000.);
    reached.borrow_mut().clear();
    assert!(controller.jump_to(100_000_000.));
    frame(&mut tree);
    assert_eq!(controller.max_offset(), 2400.);
    check(&tree, &controller, 2400., &[48, 49]);
    assert!(reached.borrow().len() < 40, "calls: {:?}", reached.borrow());
}
