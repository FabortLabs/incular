//! Mounted checks for PrimaryScrollController selection in scroll_view_test.dart.
use incular_config::{Axis, Constraints, TargetPlatform, TextDirection};
use incular_core::Size;
use incular_scroll::ScrollController;
use incular_widgets::{
    Directionality, ListView, PrimaryScrollController, ScrollBehavior, ScrollConfiguration, Widget,
    internal::WidgetTree,
};

fn mounted(
    target: TargetPlatform,
    controller: &ScrollController,
    view: impl Into<Widget>,
) -> WidgetTree {
    let scope = PrimaryScrollController::new(controller.clone(), view);
    let configuration =
        ScrollConfiguration::new(scope).behavior(ScrollBehavior::new().platform(target));
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, configuration).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree
}

#[test]
fn a_vertical_list_without_a_controller_inherits_the_primary_on_mobile_only() {
    use TargetPlatform::{Android, Fuchsia, Ios, Linux, MacOs, Windows};
    for (platform, expected) in [
        (Android, true),
        (Ios, true),
        (Fuchsia, true),
        (Linux, false),
        (MacOs, false),
        (Windows, false),
    ] {
        let controller = ScrollController::new();
        let _tree = mounted(platform, &controller, ListView::new(Vec::<Widget>::new()));
        assert_eq!(controller.has_clients(), expected, "{platform:?}");
    }
}

#[test]
fn a_forced_primary_list_attaches_the_scope_even_on_desktop() {
    let controller = ScrollController::new();
    let _tree = mounted(
        TargetPlatform::Linux,
        &controller,
        ListView::new(Vec::<Widget>::new()).primary(true),
    );
    assert!(controller.has_clients());
}

#[test]
fn primary_automatic_platforms_default_to_the_three_mobile_platforms() {
    use TargetPlatform::{Android, Fuchsia, Ios};
    let scope =
        PrimaryScrollController::new(ScrollController::new(), incular_widgets::SizedBox::new());
    assert_eq!(scope.inheriting_platforms(), [Android, Ios, Fuchsia]);
}

#[test]
fn a_nested_primary_list_cannot_see_the_scopes_controller() {
    use incular_widgets::{Builder, SizedBox};
    use std::{cell::Cell, rc::Rc};

    let found = Rc::new(Cell::new(None));
    let observed = found.clone();
    let leaf = Builder::new(move |context| {
        observed.set(Some(PrimaryScrollController::maybe_of(context).is_some()));
        Widget::from(SizedBox::new().height(25.))
    });
    let inner = ListView::new([leaf]).primary(true);
    let outer = ListView::new([SizedBox::new().height(200.).child(inner)]).primary(true);
    let controller = ScrollController::new();
    let _tree = mounted(TargetPlatform::Linux, &controller, outer);
    assert!(controller.has_clients());
    assert_eq!(found.get(), Some(false));
}

#[test]
fn a_platform_change_rebinds_the_position_without_stale_primary_scope() {
    use incular_widgets::{Builder, SizedBox};
    use std::{cell::Cell, rc::Rc};

    let controller = ScrollController::new();
    let found = Rc::new(Cell::new(None));
    let scene = |platform| {
        let observed = found.clone();
        let probe = Builder::new(move |context| {
            observed.set(Some(PrimaryScrollController::maybe_of(context).is_some()));
            Widget::from(SizedBox::new().height(800.))
        });
        let owner = PrimaryScrollController::new(controller.clone(), ListView::new([probe]));
        let config =
            ScrollConfiguration::new(owner).behavior(ScrollBehavior::new().platform(platform));
        Directionality::new(TextDirection::Ltr, config).into()
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(TargetPlatform::Linux)).unwrap();
    let size = Constraints::tight(Size::new(800., 600.));
    tree.layout(size).unwrap();
    assert!(!controller.has_clients());
    assert_eq!(found.get(), Some(true));

    tree.update(root, scene(TargetPlatform::Android)).unwrap();
    tree.layout(size).unwrap();
    assert!(controller.has_clients());
    assert_eq!(found.get(), Some(false));
    assert!(controller.jump_to(88.));
    tree.layout(size).unwrap();
    assert_eq!(controller.offset(), 88.);

    tree.update(root, scene(TargetPlatform::Windows)).unwrap();
    tree.layout(size).unwrap();
    assert!(!controller.has_clients());
    assert_eq!(found.get(), Some(true));
}

#[test]
fn configured_scope_axis_and_platform_apply_only_without_an_explicit_controller() {
    use incular_config::Axis;
    use incular_widgets::SizedBox;
    let scope_controller = ScrollController::new();
    for explicit in [false, true] {
        let local = ScrollController::new();
        let mut list =
            ListView::new([SizedBox::new().width(1200.)]).scroll_direction(Axis::Horizontal);
        if explicit {
            list = list.controller(local.clone());
        }
        let scope = PrimaryScrollController::new(scope_controller.clone(), list)
            .scroll_direction(Some(Axis::Horizontal))
            .automatically_inherit_for_platforms([TargetPlatform::Linux]);
        let mut tree = WidgetTree::new();
        tree.mount(
            Directionality::new(
                TextDirection::Ltr,
                ScrollConfiguration::new(scope)
                    .behavior(ScrollBehavior::new().platform(TargetPlatform::Linux)),
            )
            .into(),
        )
        .unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        assert_eq!(scope_controller.has_clients(), !explicit);
        assert_eq!(local.has_clients(), explicit);
    }
}

#[test]
fn page_storage_tracks_the_selected_primary_position() {
    use incular_widgets::{PageStorage, PageStorageBucket, PageStorageKey, SizedBox};

    let controller = ScrollController::new();
    let key = PageStorageKey::new("hosted-list");
    let bucket = PageStorageBucket::default();
    bucket.write_state(&key, 85.);
    let list = ListView::builder(5, |_| SizedBox::new().height(240.))
        .item_extent(240.)
        .primary(true)
        .page_storage_key(key.clone());
    let owner = PageStorage::with_bucket(bucket.clone(), list);
    let mut tree = mounted(TargetPlatform::Linux, &controller, owner);
    assert_eq!(controller.offset(), 85.);
    assert!(controller.jump_to(240.));
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(
        bucket.read_state(&key).and_then(|value| value.as_f64()),
        Some(240.)
    );
}

#[test]
fn a_vertical_grid_inherits_the_primary_controller_on_mobile_only() {
    use TargetPlatform::{Android, Fuchsia, Ios, Linux, MacOs, Windows};
    use incular_widgets::GridView;
    for (platform, expected) in [
        (Android, true),
        (Ios, true),
        (Fuchsia, true),
        (Linux, false),
        (MacOs, false),
        (Windows, false),
    ] {
        let controller = ScrollController::new();
        let _tree = mounted(
            platform,
            &controller,
            GridView::count(1, Vec::<Widget>::new()),
        );
        assert_eq!(controller.has_clients(), expected, "{platform:?}");
    }
}

#[test]
fn a_forced_primary_grid_attaches_the_scope_on_desktop() {
    use incular_widgets::GridView;
    let controller = ScrollController::new();
    let _tree = mounted(
        TargetPlatform::Linux,
        &controller,
        GridView::count(1, Vec::<Widget>::new()).primary(true),
    );
    assert!(controller.has_clients());
}

#[test]
fn a_default_grid_has_no_explicit_primary_request() {
    use incular_widgets::GridView;

    let grid = GridView::count(1, Vec::<Widget>::new());
    assert_eq!(grid.primary_setting(), None);
    assert_eq!(grid.primary(true).primary_setting(), Some(true));
}

#[test]
fn a_vertical_custom_scroll_view_inherits_the_primary_on_mobile_only() {
    use TargetPlatform::{Android, Fuchsia, Ios, Linux, MacOs, Windows};
    use incular_widgets::{CustomScrollView, Sliver};
    for (platform, expected) in [
        (Android, true),
        (Ios, true),
        (Fuchsia, true),
        (Linux, false),
        (MacOs, false),
        (Windows, false),
    ] {
        let controller = ScrollController::new();
        let _tree = mounted(
            platform,
            &controller,
            CustomScrollView::new(Vec::<Box<dyn Sliver>>::new()),
        );
        assert_eq!(controller.has_clients(), expected, "{platform:?}");
    }
}

#[test]
fn a_forced_primary_custom_view_attaches_the_scope_on_desktop() {
    use incular_widgets::{CustomScrollView, Sliver};
    let controller = ScrollController::new();
    let _tree = mounted(
        TargetPlatform::Linux,
        &controller,
        CustomScrollView::new(Vec::<Box<dyn Sliver>>::new()).primary(true),
    );
    assert!(controller.has_clients());
}

#[test]
fn custom_slivers_receive_the_selected_controller_and_resolved_rtl_direction() {
    use incular_config::Axis;
    use incular_widgets::{
        CustomScrollView, SizedBox, Sliver, SliverToBoxAdapter, internal::RenderSliver,
    };
    use std::{cell::RefCell, rc::Rc};

    struct ObservedSliver {
        calls: Rc<RefCell<Vec<(ScrollController, Axis, bool)>>>,
    }
    impl Sliver for ObservedSliver {
        fn build(&self, controller: &ScrollController) -> Widget {
            SliverToBoxAdapter::new(SizedBox::new().width(1200.)).build(controller)
        }

        fn create_render_sliver(
            &self,
            controller: &ScrollController,
            axis: Axis,
            reverse: bool,
        ) -> Box<dyn RenderSliver> {
            self.calls
                .borrow_mut()
                .push((controller.clone(), axis, reverse));
            SliverToBoxAdapter::new(SizedBox::new().width(1200.))
                .create_render_sliver(controller, axis, reverse)
        }
    }

    let controller = ScrollController::new();
    let called = Rc::new(RefCell::new(Vec::new()));
    let custom = CustomScrollView::new([Box::new(ObservedSliver {
        calls: called.clone(),
    }) as Box<dyn Sliver>])
    .scroll_direction(Axis::Horizontal)
    .primary(true);
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Rtl,
            PrimaryScrollController::new(controller.clone(), custom),
        )
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(
        called.borrow().last(),
        Some(&(controller.clone(), Axis::Horizontal, true))
    );
    assert!(controller.has_clients());
    assert_eq!(controller.max_offset(), 400.);
}

#[test]
fn default_list_and_custom_views_leave_the_primary_request_unset() {
    use incular_widgets::{CustomScrollView, Sliver};

    let list = ListView::new(Vec::<Widget>::new());
    let custom = CustomScrollView::new(Vec::<Box<dyn Sliver>>::new());
    assert_eq!(list.primary_setting(), None);
    assert_eq!(custom.primary_setting(), None);
}

#[test]
fn list_declares_always_scrollable_only_for_primary_default_cases() {
    use incular_scroll::ScrollPhysics;

    let list = || ListView::new(Vec::<Widget>::new());
    let always = Some(ScrollPhysics::ALWAYS_SCROLLABLE);
    assert_eq!(list().primary(true).configured_physics(), always);
    assert_eq!(list().primary(false).configured_physics(), None);
    assert_eq!(list().configured_physics(), always);
    assert_eq!(
        list()
            .scroll_direction(Axis::Horizontal)
            .configured_physics(),
        None
    );
    assert_eq!(
        list()
            .controller(ScrollController::new())
            .configured_physics(),
        None
    );
    assert_eq!(
        list()
            .primary(true)
            .physics(ScrollPhysics::default())
            .configured_physics(),
        Some(ScrollPhysics::default()),
    );
}

#[test]
fn primary_defaults_and_explicit_physics_control_real_empty_list_drags() {
    use incular_core::{Offset, PointerDeviceKind, PointerPhase, time::Instant};
    use incular_gestures::PointerEvent;
    use incular_scroll::{ScrollNotificationType, ScrollPhysics};
    use incular_widgets::NotificationListener;
    use std::{cell::RefCell, rc::Rc, time::Duration};

    for (primary, physics, expected) in [
        (true, None, true),
        (false, None, false),
        (false, Some(ScrollPhysics::ALWAYS_SCROLLABLE), true),
        (true, Some(ScrollPhysics::default()), false),
    ] {
        let mut list = ListView::new(Vec::<Widget>::new()).primary(primary);
        if let Some(physics) = physics {
            list = list.physics(physics);
        }
        let observed = Rc::new(RefCell::new(Vec::new()));
        let copy = observed.clone();
        let listen = NotificationListener::new(list).on_notification(move |notice| {
            if notice.kind == ScrollNotificationType::Overscroll {
                copy.borrow_mut().push(notice);
            }
            false
        });
        let scene = ScrollConfiguration::new(listen)
            .behavior(ScrollBehavior::new().platform(TargetPlatform::Android));
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, scene).into())
            .unwrap();
        let size = Constraints::tight(Size::new(800., 600.));
        let now = Instant::now();
        tree.layout(size).unwrap();
        for (phase, y, ms) in [
            (PointerPhase::Down, 100., 0),
            (PointerPhase::Move, 200., 40),
            (PointerPhase::Up, 200., 1000),
        ] {
            let time = now + Duration::from_millis(ms);
            tree.dispatch_pointer_gesture_in_window(
                0,
                1,
                PointerDeviceKind::Touch,
                PointerEvent {
                    pointer: 1,
                    position: Offset::new(100., y),
                    phase,
                    time,
                },
            );
            tree.layout(size).unwrap();
            tree.update_compositor(time).unwrap();
        }
        let seen = observed.borrow();
        assert_eq!(
            !seen.is_empty(),
            expected,
            "primary={primary}, physics={physics:?}"
        );
        assert!(seen.iter().all(|notice| {
            notice.metrics.min_scroll_extent == 0.
                && notice.metrics.max_scroll_extent == 0.
                && notice.metrics.pixels == 0.
                && notice.overscroll < 0.
        }));
    }
}

#[test]
fn an_explicit_position_stays_local_in_horizontal_and_vertical_views() {
    use incular_widgets::{CustomScrollView, GridView, Sliver};

    for axis in [Axis::Horizontal, Axis::Vertical] {
        let custom = ScrollController::new();
        let list = ScrollController::new();
        let grid = ScrollController::new();
        let views = [
            (
                "CustomScrollView",
                custom.clone(),
                Widget::from(
                    CustomScrollView::new(Vec::<Box<dyn Sliver>>::new())
                        .scroll_direction(axis)
                        .controller(custom),
                ),
            ),
            (
                "ListView",
                list.clone(),
                Widget::from(
                    ListView::new(Vec::<Widget>::new())
                        .scroll_direction(axis)
                        .controller(list),
                ),
            ),
            (
                "GridView",
                grid.clone(),
                Widget::from(
                    GridView::count(1, Vec::<Widget>::new())
                        .scroll_direction(axis)
                        .controller(grid),
                ),
            ),
        ];
        for (name, local, view) in views {
            let primary = ScrollController::new();
            let _tree = mounted(TargetPlatform::Android, &primary, view);
            assert!(!primary.has_clients(), "{name}, {axis:?}");
            assert!(local.has_clients(), "{name}, {axis:?}");
        }
    }
}

#[test]
fn default_horizontal_views_without_controllers_do_not_attach_the_vertical_scope() {
    use incular_widgets::{CustomScrollView, GridView, Sliver};

    let views = [
        Widget::from(
            CustomScrollView::new(Vec::<Box<dyn Sliver>>::new()).scroll_direction(Axis::Horizontal),
        ),
        Widget::from(ListView::new(Vec::<Widget>::new()).scroll_direction(Axis::Horizontal)),
        Widget::from(GridView::count(1, Vec::<Widget>::new()).scroll_direction(Axis::Horizontal)),
    ];
    for view in views {
        let primary = ScrollController::new();
        let _tree = mounted(TargetPlatform::Android, &primary, view);
        assert!(!primary.has_clients());
    }
}
