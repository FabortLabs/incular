use incular_config::Constraints;
use incular_core::{Offset, Size, UniqueKey};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_widgets::internal::Key;
use incular_widgets::{
    KeyedSubtree, ListView, PageStorage, PageStorageBucket, PageStorageKey, SizedBox, Widget,
};

#[test]
fn a_page_storage_key_above_the_view_restores_its_offset_across_fresh_controllers() {
    let storage = PageStorageBucket::default();
    let record = PageStorageKey::new("ListView");
    let viewport = Constraints::tight(Size::new(800., 600.));
    let row_key = |index| Key::from(format!("page storage row {index}").as_str());
    let scene = |controller: &ScrollController| {
        let rows = (0..50)
            .map(|index| Widget::from(SizedBox::new().height(100.)).with_key(row_key(index)));
        // The list is always a new subtree. The storage address belongs to
        // its ancestor, not to the list's own retained identity or controller.
        let list = Widget::from(ListView::new(rows).controller(controller.clone()))
            .with_key(Key::from(UniqueKey::new().id()));
        Widget::from(PageStorage::with_bucket(
            storage.clone(),
            KeyedSubtree::new(record.clone(), list),
        ))
    };
    let top_left = |runtime: &Runtime, index| {
        let tree = runtime.tree();
        let row = tree.element_with_key(&row_key(index)).expect("visible row");
        tree.element_bounds(row).unwrap().origin
    };
    let first = ScrollController::new().with_initial_scroll_offset(200.);
    let mut runtime = Runtime::new(scene(&first)).unwrap();
    runtime.run_frame(viewport).unwrap();
    assert_eq!(first.offset(), 200.);
    assert_eq!(top_left(&runtime, 2), Offset::ZERO);
    assert!(first.jump_to(2_000.));
    runtime.run_frame(viewport).unwrap();
    assert_eq!(top_left(&runtime, 20), Offset::ZERO);

    let second = ScrollController::new().with_initial_scroll_offset(25.);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(&second)).unwrap();
    runtime.run_frame(viewport).unwrap();
    assert_eq!(second.offset(), 2_000.);
    assert_eq!(top_left(&runtime, 20), Offset::ZERO);
    assert!(first.attachment_id().is_none());
    first.jump_to(300.);
    assert_eq!(
        storage.read_state(&record),
        Some(serde_json::json!(2_000.0))
    );

    let third = ScrollController::new()
        .with_initial_scroll_offset(100.)
        .with_keep_scroll_offset(false);
    runtime.schedule_update(root, scene(&third)).unwrap();
    runtime.run_frame(viewport).unwrap();
    assert_eq!(third.offset(), 100.);
    assert_eq!(top_left(&runtime, 1), Offset::ZERO);
    assert!(third.jump_to(400.));
    assert_eq!(
        storage.read_state(&record),
        Some(serde_json::json!(2_000.0))
    );
}

#[test]
fn the_closest_bucket_and_full_nested_key_chain_separate_scroll_positions() {
    use incular_widgets::{Column, PageStorageIdentifier};

    let outer = PageStorageBucket::default();
    let closest = PageStorageBucket::default();
    let common = PageStorageKey::new("inner");
    let left_key = PageStorageKey::new("outer-left");
    let right_key = PageStorageKey::new("outer-right");
    let left = ScrollController::new();
    let right = ScrollController::new();
    let list = |key: &PageStorageKey, controller: &ScrollController| {
        Widget::from(KeyedSubtree::new(
            key.clone(),
            KeyedSubtree::new(
                common.clone(),
                SizedBox::new().height(140.).child(
                    ListView::new([SizedBox::new().height(1_000.)]).controller(controller.clone()),
                ),
            ),
        ))
    };
    let scene = PageStorage::with_bucket(
        outer.clone(),
        KeyedSubtree::new(
            PageStorageKey::new("outside closest bucket"),
            SizedBox::expand().child(PageStorage::with_bucket(
                closest.clone(),
                Column::new([list(&left_key, &left), list(&right_key, &right)]),
            )),
        ),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert!(left.jump_to(123.));
    assert!(right.jump_to(456.));
    assert_eq!(
        closest.read_state(PageStorageIdentifier::new([common.clone(), left_key])),
        Some(serde_json::json!(123.0)),
    );
    assert_eq!(
        closest.read_state(PageStorageIdentifier::new([common, right_key])),
        Some(serde_json::json!(456.0)),
    );
    assert!(outer.is_empty());
}

#[test]
fn a_saved_explicit_page_storage_key_beats_the_controllers_initial_offset() {
    let key = PageStorageKey::new("explicit viewport address");
    let storage = PageStorageBucket::default();
    storage.write_state(&key, 800.);
    let controller = ScrollController::new().with_initial_scroll_offset(75.);
    let mut runtime = Runtime::new(
        PageStorage::with_bucket(
            storage,
            ListView::new([SizedBox::new().height(2_000.)])
                .page_storage_key(key)
                .controller(controller.clone()),
        )
        .into(),
    )
    .unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(bounds).unwrap();
    assert_eq!(controller.offset(), 800.);
    runtime.run_frame(bounds).unwrap();
    assert_eq!(controller.offset(), 800.);
}

fn check_live_bucket_change(explicit_key: bool) {
    let a = PageStorageBucket::default();
    let b = PageStorageBucket::default();
    let key = PageStorageKey::new("scroll viewport");
    let bounds = Constraints::tight(Size::new(800., 600.));
    let scene = |bucket: &PageStorageBucket, controller: &ScrollController| {
        let list = ListView::new([SizedBox::new().height(2_000.)]).controller(controller.clone());
        let list = if explicit_key {
            Widget::from(list.page_storage_key(key.clone()))
        } else {
            Widget::from(KeyedSubtree::new(key.clone(), list))
        };
        PageStorage::with_bucket(bucket.clone(), list).into()
    };
    let seed = ScrollController::new();
    let mut seed_view = Runtime::new(scene(&b, &seed)).unwrap();
    seed_view.run_frame(bounds).unwrap();
    assert!(seed.jump_to(50.));
    drop(seed_view);
    assert_eq!(b.read_state(&key), Some(serde_json::json!(50.0)));

    let live = ScrollController::new();
    let mut rt = Runtime::new(scene(&a, &live)).unwrap();
    rt.run_frame(bounds).unwrap();
    let attachment = live.attachment_id().unwrap();
    assert!(live.jump_to(200.));
    rt.run_frame(bounds).unwrap();
    assert_eq!(a.read_state(&key), Some(serde_json::json!(200.0)));
    let root = rt.tree().root().unwrap();
    rt.schedule_update(root, scene(&b, &live)).unwrap();
    rt.run_frame(bounds).unwrap();
    assert_eq!(live.attachment_id(), Some(attachment));
    assert_eq!(
        live.offset(),
        200.,
        "scope change cannot restore an already mounted position"
    );

    assert!(live.jump_to(500.));
    rt.run_frame(bounds).unwrap();
    assert_eq!(a.read_state(&key), Some(serde_json::json!(200.0)));
    assert_eq!(b.read_state(&key), Some(serde_json::json!(500.0)));
    drop(rt);
    for (bucket, expected) in [(&a, 200.), (&b, 500.)] {
        let restored = ScrollController::new();
        let mut mounted = Runtime::new(scene(bucket, &restored)).unwrap();
        mounted.run_frame(bounds).unwrap();
        assert_eq!(restored.offset(), expected);
    }
}

#[test]
fn mounted_scroll_saves_into_a_replacement_ancestor_bucket_without_restoring_it() {
    check_live_bucket_change(false);
}

#[test]
fn mounted_scroll_applies_the_same_bucket_change_to_explicit_addresses() {
    check_live_bucket_change(true);
}

#[test]
fn moving_one_global_viewport_rekeys_saves_without_restoring_or_reattaching() {
    use incular_config::TextDirection;
    use incular_widgets::{Directionality, GlobalKey, Row};

    let a = PageStorageBucket::default();
    let b = PageStorageBucket::default();
    let left_address = PageStorageKey::new("left scroll");
    let right_address = PageStorageKey::new("right scroll");
    let controller = ScrollController::new();
    let global = GlobalKey::new();
    let key = Key::from(global);
    let viewport = Widget::from(
        ListView::new([SizedBox::new().height(2_000.)]).controller(controller.clone()),
    )
    .with_key(global);
    let pane = |bucket: &PageStorageBucket, address: &PageStorageKey, selected: bool| {
        let child = if selected {
            Widget::from(KeyedSubtree::new(address.clone(), viewport.clone()))
        } else {
            SizedBox::shrink().into()
        };
        Widget::from(
            SizedBox::new()
                .width(400.)
                .child(PageStorage::with_bucket(bucket.clone(), child)),
        )
    };
    let scene = |right: bool| {
        Directionality::new(
            TextDirection::Ltr,
            Row::new([
                pane(&a, &left_address, !right),
                pane(&b, &right_address, right),
            ]),
        )
        .into()
    };
    let bounds = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(scene(false)).unwrap();
    runtime.run_frame(bounds).unwrap();
    let element = runtime.tree().element_with_key(&key).unwrap();
    let attachment = controller.attachment_id().unwrap();
    assert!(controller.jump_to(200.));
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(true)).unwrap();
    runtime.run_frame(bounds).unwrap();
    assert_eq!(runtime.tree().element_with_key(&key), Some(element));
    assert_eq!(controller.attachment_id(), Some(attachment));
    assert_eq!(controller.offset(), 200.);
    assert!(controller.jump_to(500.));
    assert_eq!(a.read_state(&left_address), Some(serde_json::json!(200.0)));
    assert_eq!(b.read_state(&right_address), Some(serde_json::json!(500.0)));
    assert!(b.read_state(&left_address).is_none());
}

#[test]
fn a_zero_height_list_cannot_donate_its_saved_offset_to_another_key() {
    use incular_config::Alignment;
    use incular_widgets::Align;

    let bucket = PageStorageBucket::default();
    let controller = ScrollController::new().with_initial_scroll_offset(91.);
    let frame = Constraints::tight(Size::new(800., 600.));
    let scene = |address: Option<&str>, height| {
        let child = match address {
            Some(address) => Widget::from(KeyedSubtree::new(
                PageStorageKey::new(address),
                SizedBox::new().width(200.).height(height).child(
                    ListView::new([SizedBox::new().height(2_000.)]).controller(controller.clone()),
                ),
            )),
            None => SizedBox::shrink().into(),
        };
        PageStorage::with_bucket(bucket.clone(), Align::new(Alignment::TOP_LEFT, child)).into()
    };
    let mut runtime = Runtime::new(scene(Some("saved"), 200.)).unwrap();
    runtime.run_frame(frame).unwrap();
    assert_eq!(controller.try_offset(), Ok(91.));
    assert_eq!(controller.try_jump_to(420.), Ok(true));
    runtime.run_frame(frame).unwrap();
    let root = runtime.tree().root().unwrap();
    let pump = |runtime: &mut Runtime, address, height| {
        runtime
            .schedule_update(root, scene(address, height))
            .unwrap();
        runtime.run_frame(frame).unwrap();
    };
    pump(&mut runtime, None, 0.);
    assert!(!controller.has_clients());
    pump(&mut runtime, Some("saved"), 0.);
    assert!(controller.has_clients());
    assert_eq!(controller.viewport_extent(), 0.);
    pump(&mut runtime, Some("fresh"), 200.);
    assert_eq!(controller.try_offset(), Ok(91.));
    pump(&mut runtime, Some("saved"), 0.);
    let retained = controller.attachment_id().unwrap();
    pump(&mut runtime, Some("saved"), 200.);
    assert_eq!(controller.attachment_id(), Some(retained));
    assert_eq!(controller.try_offset(), Ok(420.));
}
