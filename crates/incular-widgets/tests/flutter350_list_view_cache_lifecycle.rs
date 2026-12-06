//! Flutter 3.50 ListView default control, cache and underflow fixtures.
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, Offset, PointerDeviceKind, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_scroll::ScrollController;
use incular_widgets::{
    Builder, Center, Directionality, ListView, SizedBox, Text, TextDirection, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn direction(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn frame(tree: &mut WidgetTree, at: Instant) {
    tree.pump_scroll_flings(at, false);
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(at).unwrap();
}

fn row_key(index: usize) -> Key {
    Key::Value(70200 + index as u64)
}

fn rows(count: usize) -> impl Iterator<Item = Widget> {
    (0..count).map(|index| Widget::from(Text::new(index.to_string())).with_key(row_key(index)))
}

fn visible(tree: &WidgetTree, count: usize) -> Vec<usize> {
    (0..count)
        .filter(|index| {
            tree.element_with_key(&row_key(*index))
                .and_then(|element| tree.element_bounds(element))
                .is_some_and(|rect| {
                    rect.origin.y < VIEW.height && rect.origin.y + rect.size.height > 0.
                })
        })
        .collect()
}

fn drag(tree: &mut WidgetTree, at: Instant, delta: f32) {
    for (phase, y, millis) in [
        (PointerPhase::Down, 300., 0),
        (PointerPhase::Move, 300. + delta / 2., 50),
        (PointerPhase::Move, 300. + delta, 100),
        (PointerPhase::Up, 300. + delta, 380),
    ] {
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: 1,
                phase,
                position: Offset::new(400., y),
                time: at + Duration::from_millis(millis),
            },
        );
    }
}

#[test]
fn empty_list_with_a_fixed_extent_in_center_is_still_a_real_viewport() {
    let controller = ScrollController::new();
    let list = ListView::new(rows(0))
        .item_extent(100.)
        .controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(direction(Center::new(list))).unwrap();
    frame(&mut tree, Instant::now());
    assert!(controller.has_clients());
    assert_eq!(controller.metrics().viewport_dimension, 600.);
    assert_eq!(controller.max_offset(), 0.);
    assert!(tree.element_with_key(&row_key(0)).is_none());
}

#[test]
fn item_extent_propagates_to_the_child_and_visible_rows_follow_touch() {
    let controller = ScrollController::new();
    let list = ListView::new(
        (0..20)
            .map(|index| Widget::box_(Size::new(20., 1.), Color::WHITE).with_key(row_key(index))),
    )
    .item_extent(200.)
    .controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(direction(list)).unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    let first = tree.element_with_key(&row_key(0)).unwrap();
    assert_eq!(tree.element_bounds(first).unwrap().size.height, 200.);
    assert_eq!(visible(&tree, 20), [0, 1, 2]);

    drag(&mut tree, at, -250.);
    frame(&mut tree, at + Duration::from_millis(400));
    assert_eq!(visible(&tree, 20), [1, 2, 3, 4]);

    let later = at + Duration::from_millis(500);
    drag(&mut tree, later, 200.);
    frame(&mut tree, later + Duration::from_millis(400));
    assert_eq!(visible(&tree, 20), [0, 1, 2, 3]);
}

#[test]
fn distant_fixed_extent_jumps_build_only_the_new_cache_window_on_layout() {
    let controller = ScrollController::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    let list = ListView::new((0..20).map(|index| {
        let log = log.clone();
        Builder::new(move |_| {
            log.borrow_mut().push(index);
            Text::new(index.to_string()).into()
        })
    }))
    .item_extent(200.)
    .controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(direction(list)).unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    assert_eq!(std::mem::take(&mut *log.borrow_mut()), [0, 1, 2, 3, 4]);

    controller.jump_to(2025.);
    assert!(log.borrow().is_empty());
    frame(&mut tree, at + Duration::from_millis(16));
    assert_eq!(
        std::mem::take(&mut *log.borrow_mut()),
        [8, 9, 10, 11, 12, 13, 14]
    );

    controller.jump_to(975.);
    assert!(log.borrow().is_empty());
    frame(&mut tree, at + Duration::from_millis(32));
    assert_eq!(std::mem::take(&mut *log.borrow_mut()), [7, 6, 5, 4, 3]);

    controller.jump_to(3200.);
    assert!(log.borrow().is_empty());
    frame(&mut tree, at + Duration::from_millis(48));
    assert_eq!(
        std::mem::take(&mut *log.borrow_mut()),
        [14, 15, 16, 17, 18, 19]
    );

    // Without a retained child to prepend to, even a backward jump
    // starts at the first index and builds forwards.
    controller.jump_to(75.);
    assert!(log.borrow().is_empty());
    frame(&mut tree, at + Duration::from_millis(64));
    assert_eq!(std::mem::take(&mut *log.borrow_mut()), [0, 1, 2, 3, 4]);
}

#[test]
fn expanding_an_underfull_fixed_extent_list_materializes_new_rows() {
    let controller = ScrollController::new();
    let scene = |count| {
        direction(
            ListView::new(rows(count))
                .item_extent(100.)
                .controller(controller.clone()),
        )
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(0)).unwrap();
    let at = Instant::now();
    for (step, count) in [0usize, 2, 5].into_iter().enumerate() {
        if step > 0 {
            tree.update(root, scene(count)).unwrap();
        }
        frame(&mut tree, at + Duration::from_millis(step as u64 * 16));
        assert_eq!(visible(&tree, 6), (0..count).collect::<Vec<_>>());
        assert_eq!(controller.max_offset(), 0.);
    }
}

#[test]
fn the_cache_materializes_padded_content_even_at_zero_viewport_extent() {
    let child = Widget::from(Text::new("padded")).with_key(row_key(0));
    let list = ListView::new([child]).padding(EdgeInsets::all(8.));
    let mut tree = WidgetTree::new();
    tree.mount(direction(Center::new(
        SizedBox::new().width(0.).height(0.).child(list),
    )))
    .unwrap();
    frame(&mut tree, Instant::now());
    let padded = tree
        .element_with_key(&row_key(0))
        .expect("row is mounted within the cache");
    let bounds = tree.element_bounds(padded).unwrap();
    assert_eq!(bounds.origin, Offset::new(408., 308.));
}

#[test]
fn cache_size_does_not_force_or_suppress_a_viewport_paint_clip() {
    use incular_core::Rect;
    use incular_rendering::PaintCommand;

    for fixed in [false, true] {
        for overflow in [false, true] {
            let heights: &[f32] = match (fixed, overflow) {
                (_, false) => &[100.],
                (false, true) => &[90., 110., 80.],
                (true, true) => &[100., 100., 100.],
            };
            let list = ListView::new(heights.iter().enumerate().map(|(index, height)| {
                Widget::from(
                    SizedBox::new()
                        .height(*height)
                        .child(Widget::box_(Size::new(10., 10.), Color::WHITE)),
                )
                .with_key(row_key(index))
            }))
            .cache_extent(500.);
            let list = if fixed { list.item_extent(100.) } else { list };

            let mut tree = WidgetTree::new();
            tree.mount(direction(Center::new(
                SizedBox::new().height(200.).child(list),
            )))
            .unwrap();
            frame(&mut tree, Instant::now());
            let last = tree.element_with_key(&row_key(heights.len() - 1));
            assert!(last.is_some(), "all children are cached");
            let clips = tree
                .paint()
                .commands()
                .iter()
                .filter_map(|command| match command {
                    PaintCommand::PushClip { rect } => Some(*rect),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let expected = Rect::from_origin_size(Offset::new(0., 200.), Size::new(800., 200.));
            if overflow {
                assert_eq!(clips, [expected], "fixed={fixed}");
            } else {
                assert!(clips.is_empty(), "fixed={fixed}: {clips:?}");
            }
        }
    }
}

#[test]
fn retained_list_position_publishes_the_new_dimension_for_each_axis() {
    use incular_config::Axis;

    let controller = ScrollController::new();
    let scene = |axis| {
        let content = ListView::new([SizedBox::square(50.)])
            .controller(controller.clone())
            .item_extent(50.)
            .scroll_direction(axis);
        direction(Center::new(
            SizedBox::new().width(100.).height(200.).child(content),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Axis::Horizontal)).unwrap();
    let at = Instant::now();
    for (step, (axis, extent)) in [
        (Axis::Horizontal, 100.),
        (Axis::Vertical, 200.),
        (Axis::Horizontal, 100.),
    ]
    .into_iter()
    .enumerate()
    {
        if step > 0 {
            tree.update(root, scene(axis)).unwrap();
        }
        frame(&mut tree, at + Duration::from_millis(step as u64 * 16));
        assert_eq!(controller.metrics().viewport_dimension, extent);
        assert_eq!(controller.metrics().axis, axis);
    }
}

#[test]
fn bounded_shrink_wrap_keeps_cached_rows_hidden_after_a_semantics_update() {
    let controller = ScrollController::new();
    let list =
        ListView::new((0..20).map(|index| {
            Widget::from(Text::new(format!("Text {index}"))).with_key(row_key(index))
        }))
        .item_extent(100.)
        .shrink_wrap(true)
        .controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(direction(SizedBox::new().height(400.).child(list)))
        .unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    tree.update_semantics();

    // Like the pinned fixture, the tight root constraints take precedence
    // over the root SizedBox's requested 400 px height.
    assert_eq!(controller.metrics().viewport_dimension, 600.);
    let row_semantics = |tree: &WidgetTree, index: usize| {
        let label = format!("Text {index}");
        tree.semantics().iter().find_map(|(id, node)| {
            (node.label.as_deref() == Some(label.as_str())).then_some((id, node.state.hidden))
        })
    };
    assert_eq!(row_semantics(&tree, 5).map(|(_, h)| h), Some(false));
    for index in 6..=8 {
        assert!(tree.element_with_key(&row_key(index)).is_some());
        assert_eq!(row_semantics(&tree, index).map(|(_, h)| h), Some(true));
    }
    assert!(tree.element_with_key(&row_key(9)).is_none());
    let before = row_semantics(&tree, 6);
    let row = tree.element_with_key(&row_key(6)).unwrap();
    assert!(tree.mark_needs_semantics_update(tree.render_id(row).unwrap()));
    frame(&mut tree, at + Duration::from_millis(16));
    tree.update_semantics();
    assert_eq!(row_semantics(&tree, 6), before);
}

#[test]
fn list_applies_only_main_axis_safe_padding_and_preserves_remaining_media_insets() {
    use incular_widgets::{MediaQuery, MediaQueryData};

    let captured = Rc::new(RefCell::new(None));
    let next = Builder::new({
        let captured = captured.clone();
        move |context| {
            captured.replace(Some(MediaQuery::padding_of(context)));
            SizedBox::new().height(1.).into()
        }
    });
    let top = Widget::from(Text::new("top")).with_key(row_key(0));
    let list = ListView::new([top, next.into()]);
    let scene = direction(MediaQuery::new(
        MediaQueryData {
            safe_insets: EdgeInsets::all(30.),
            ..Default::default()
        },
        list,
    ));
    let mut tree = WidgetTree::new();
    tree.mount(scene).unwrap();
    frame(&mut tree, Instant::now());
    let top = tree.element_with_key(&row_key(0)).unwrap();
    assert_eq!(tree.element_bounds(top).unwrap().origin.y, 30.);
    assert_eq!(*captured.borrow(), Some(EdgeInsets::symmetric(30., 0.)));
}

#[test]
fn horizontal_underfull_list_still_publishes_an_implicit_scroll_pane() {
    use incular_config::Axis;
    use incular_semantics::Role;

    let controller = ScrollController::new();
    let list = ListView::new([SizedBox::new().height(100.)])
        .scroll_direction(Axis::Horizontal)
        .item_extent(100.)
        .controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(direction(Center::new(
        SizedBox::new().height(200.).child(list),
    )))
    .unwrap();
    frame(&mut tree, Instant::now());
    tree.update_semantics();

    assert_eq!(controller.metrics().viewport_dimension, 800.);
    assert_eq!(controller.max_offset(), 0.);
    let semantic_tree = tree.semantics();
    let viewport = semantic_tree.node(semantic_tree.root().unwrap()).unwrap();
    assert_eq!(viewport.role, Role::GenericContainer);
    assert!(viewport.actions.is_empty());
    assert!(!viewport.state.has_implicit_scrolling);
    let [owner] = viewport.children.as_slice() else {
        panic!("the viewport owns exactly one scroll pane");
    };
    let owner = semantic_tree.node(*owner).unwrap();
    assert_eq!(owner.role, Role::ScrollView);
    assert!(owner.state.has_implicit_scrolling);
    assert!(owner.actions.is_empty(), "an underfull list cannot scroll");
    let metrics = owner.state.scroll_metrics.unwrap();
    assert_eq!(metrics.child_count, Some(1));
    assert_eq!(metrics.first_visible_index, Some(0));
    assert_eq!(metrics.offset, 0.);
    assert_eq!(metrics.minimum, 0.);
    assert_eq!(metrics.maximum, 0.);
    let [item] = owner.children.as_slice() else {
        panic!("the blank indexed row remains a structural child");
    };
    let item = semantic_tree.node(*item).unwrap();
    assert_eq!(item.role, Role::GenericContainer);
    assert!(item.label.is_none() && item.actions.is_empty() && item.children.is_empty());
    assert_eq!(item.state.item_index, Some(0));
    assert_eq!(
        item.bounds,
        incular_core::Rect::from_origin_size(Offset::new(0., 200.), Size::new(100., 200.))
    );
}

#[test]
fn growing_a_horizontal_list_retains_its_scroll_owner_and_reports_the_visible_index() {
    use incular_config::Axis;
    use incular_semantics::{Role, SemanticActionKind};

    let controller = ScrollController::new();
    let scene = |count| {
        let rows = (0..count)
            .map(|index| {
                let item = SizedBox::new().height(100.);
                if index == 0 {
                    Widget::from(item)
                } else {
                    item.child(Text::new(format!("item {index}"))).into()
                }
            })
            .collect::<Vec<_>>();
        direction(Center::new(
            SizedBox::new().height(200.).child(
                ListView::new(rows)
                    .scroll_direction(Axis::Horizontal)
                    .item_extent(100.)
                    .controller(controller.clone()),
            ),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(1)).unwrap();
    let owner_id = |tree: &WidgetTree| {
        let semantics = tree.semantics();
        let viewport = semantics.node(semantics.root().unwrap()).unwrap();
        assert!(viewport.actions.is_empty());
        let [child] = viewport.children.as_slice() else {
            panic!("the viewport has exactly one action owner");
        };
        assert_eq!(semantics.node(*child).unwrap().role, Role::ScrollView);
        *child
    };
    let now = Instant::now();
    frame(&mut tree, now);
    tree.update_semantics();
    let owner = owner_id(&tree);
    assert!(tree.semantics().node(owner).unwrap().actions.is_empty());

    tree.update(root, scene(12)).unwrap();
    frame(&mut tree, now + Duration::from_millis(16));
    tree.update_semantics();
    assert_eq!(owner_id(&tree), owner);
    let active = tree.semantics().node(owner).unwrap();
    assert!(active.actions.contains(&SemanticActionKind::ScrollLeft));
    assert!(!active.actions.contains(&SemanticActionKind::ScrollRight));
    assert_eq!(
        active.state.scroll_metrics.unwrap().first_visible_index,
        Some(0)
    );

    assert!(controller.jump_to(400.));
    frame(&mut tree, now + Duration::from_millis(32));
    tree.update_semantics();
    assert_eq!(owner_id(&tree), owner);
    let active = tree.semantics().node(owner).unwrap();
    assert!(!active.actions.contains(&SemanticActionKind::ScrollLeft));
    assert!(active.actions.contains(&SemanticActionKind::ScrollRight));
    assert_eq!(
        active.state.scroll_metrics.unwrap().first_visible_index,
        Some(4)
    );
}

#[test]
fn automatic_keep_alive_retains_only_requested_rows_across_a_large_jump() {
    use incular_widgets::{AutomaticKeepAliveClient, AutomaticKeepAliveClientController};

    let controller = ScrollController::new();
    let scene = |keep_zero| {
        let list = ListView::new((0..200).map(move |index| {
            Builder::new(move |_| {
                let keep = index % 3 == 0 && (keep_zero || index > 2);
                let client = AutomaticKeepAliveClientController::new(keep);
                let child =
                    Widget::from(Text::new(format!("{index}:{keep}"))).with_key(row_key(index));
                SizedBox::new()
                    .height(14.)
                    .child(AutomaticKeepAliveClient::new(client, child))
                    .into()
            })
        }))
        .controller(controller.clone());
        direction(list)
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false)).unwrap();
    let start = Instant::now();
    for (step, keep_zero) in [false, true].into_iter().enumerate() {
        let at = start + Duration::from_millis(step as u64 * 100);
        if step > 0 {
            tree.update(root, scene(keep_zero)).unwrap();
        }
        frame(&mut tree, at);
        let row = |tree: &WidgetTree, index| tree.element_with_key(&row_key(index));
        let first = row(&tree, 0).unwrap();
        let retained = row(&tree, 3).unwrap();
        assert!(row(&tree, 1).is_some() && row(&tree, 2).is_some());
        assert!(row(&tree, 116).is_none());
        assert!(controller.jump_to(1025.));
        frame(&mut tree, at + Duration::from_millis(16));
        tree.update_semantics();
        assert_eq!(controller.offset(), 1025.);
        assert_eq!(row(&tree, 0) == Some(first), keep_zero);
        assert!(row(&tree, 1).is_none() && row(&tree, 2).is_none());
        assert_eq!(row(&tree, 3), Some(retained));
        assert!(row(&tree, 116).is_some());
        assert!(
            !tree
                .semantics()
                .iter()
                .any(|(_, node)| { node.label.as_deref() == Some("3:true") && !node.state.hidden })
        );

        // Rebuild the descriptor and return while state is held offstage.
        tree.update(root, scene(keep_zero)).unwrap();
        assert!(controller.jump_to(0.));
        frame(&mut tree, at + Duration::from_millis(32));
        frame(&mut tree, at + Duration::from_millis(48));
        assert_eq!(row(&tree, 3), Some(retained));
        if keep_zero {
            assert_eq!(row(&tree, 0), Some(first));
        }
        for index in 0..=3 {
            assert!(row(&tree, index).is_some());
        }
    }
}

#[test]
fn scoped_media_padding_updates_in_place_without_rebuilding_rows_during_scroll() {
    use incular_widgets::{MediaQuery, MediaQueryData};

    let controller = ScrollController::new();
    let built = Rc::new(RefCell::new(Vec::new()));
    let tracked = Builder::new({
        let built = built.clone();
        move |context| {
            built.borrow_mut().push((
                MediaQuery::padding_of(context),
                MediaQuery::view_padding_of(context),
            ));
            Widget::from(Text::new("tracked")).with_key(row_key(0))
        }
    });
    let list = ListView::new(std::iter::once(Widget::from(tracked)).chain(rows(30).skip(1)))
        .item_extent(100.)
        .controller(controller.clone());
    let list: Widget = list.into();
    let scene = |top, left| {
        direction(MediaQuery::new(
            MediaQueryData {
                safe_insets: EdgeInsets::only(left, top, 12., 0.),
                view_padding: EdgeInsets::all(73.),
                ..Default::default()
            },
            list.clone(),
        ))
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(30., 20.)).unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    let tracked = tree.element_with_key(&row_key(0)).unwrap();
    assert_eq!(tree.element_bounds(tracked).unwrap().origin.y, 30.);
    let before = [(EdgeInsets::only(20., 0., 12., 0.), EdgeInsets::all(73.))];
    assert_eq!(built.borrow().as_slice(), &before);
    assert!(controller.jump_to(15.));
    frame(&mut tree, at + Duration::from_millis(16));
    assert_eq!(tree.element_bounds(tracked).unwrap().origin.y, 15.);
    assert_eq!(built.borrow().as_slice(), &before);

    tree.update(root, scene(0., 25.)).unwrap();
    frame(&mut tree, at + Duration::from_millis(32));
    assert_eq!(tree.element_with_key(&row_key(0)), Some(tracked));
    assert_eq!(tree.element_bounds(tracked).unwrap().origin.y, -15.);
    assert_eq!(
        built.borrow().last().copied(),
        Some((EdgeInsets::only(25., 0., 12., 0.), EdgeInsets::all(73.),))
    );
    assert_eq!(built.borrow().len(), 2);
}

#[test]
fn explicitly_zero_list_padding_leaves_all_nearest_media_padding_visible() {
    use incular_widgets::{MediaQuery, MediaQueryData};

    let child = Builder::new(|context| {
        assert_eq!(MediaQuery::padding_of(context), EdgeInsets::all(30.));
        Widget::from(Text::new("top")).with_key(row_key(0))
    });
    let list = ListView::new([child]).padding(EdgeInsets::ZERO);
    let mut tree = WidgetTree::new();
    tree.mount(direction(MediaQuery::new(
        MediaQueryData {
            safe_insets: EdgeInsets::all(30.),
            ..Default::default()
        },
        list,
    )))
    .unwrap();
    frame(&mut tree, Instant::now());
    let top = tree.element_with_key(&row_key(0)).unwrap();
    assert_eq!(tree.element_bounds(top).unwrap().origin.y, 0.);
}

#[test]
fn custom_delegate_observes_only_the_final_inclusive_cache_range() {
    use incular_widgets::{SliverChildDelegate, SliverChildListDelegate};

    struct Observer {
        children: SliverChildListDelegate,
        layouts: Rc<RefCell<Vec<(usize, usize)>>>,
    }

    impl SliverChildDelegate for Observer {
        fn build(&self, index: usize) -> Option<Widget> {
            self.children.build(index)
        }

        fn estimated_child_count(&self) -> usize {
            self.children.estimated_child_count()
        }

        fn did_finish_layout(&self, first: usize, last: usize) {
            self.layouts.borrow_mut().push((first, last));
        }
    }

    let controller = ScrollController::new();
    let layouts = Rc::new(RefCell::new(Vec::new()));
    let scene = |height, count| {
        direction(
            ListView::custom(Observer {
                children: SliverChildListDelegate::new(rows(count)),
                layouts: layouts.clone(),
            })
            .item_extent(height)
            .controller(controller.clone()),
        )
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(110., 20)).unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    assert_eq!(std::mem::take(&mut *layouts.borrow_mut()), [(0, 7)]);
    tree.update(root, scene(210., 20)).unwrap();
    frame(&mut tree, at + Duration::from_millis(16));
    assert_eq!(std::mem::take(&mut *layouts.borrow_mut()), [(0, 4)]);
    drag(&mut tree, at + Duration::from_millis(20), -600.);
    assert!(layouts.borrow().is_empty());
    frame(&mut tree, at + Duration::from_millis(420));
    assert_eq!(std::mem::take(&mut *layouts.borrow_mut()), [(1, 6)]);

    tree.update(root, scene(210., 0)).unwrap();
    frame(&mut tree, at + Duration::from_millis(436));
    assert_eq!(std::mem::take(&mut *layouts.borrow_mut()), [(0, 0)]);
    frame(&mut tree, at + Duration::from_millis(452));
    assert!(layouts.borrow().is_empty());
}
