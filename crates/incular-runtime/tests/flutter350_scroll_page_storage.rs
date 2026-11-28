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
