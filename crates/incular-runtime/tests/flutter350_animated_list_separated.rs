//! AnimatedList.separated with actual retained item and separator widgets.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    time::{Duration, Instant},
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    AnimatedList, AnimatedListController, Directionality, Widget, internal::Key,
};

const ITEM: u64 = 100;
const SEPARATOR: u64 = 200;
const OUT_ITEM: u64 = 300;
const OUT_SEPARATOR: u64 = 400;

fn tile(key: u64) -> Widget {
    Widget::box_(Size::new(600., 100.), Color::WHITE).with_key(Key::Value(key))
}

fn alternating(count: usize, item: u64, separator: u64) -> Vec<u64> {
    (0..count.saturating_mul(2).saturating_sub(1))
        .map(|slot| (if slot % 2 == 0 { item } else { separator }) + (slot / 2) as u64)
        .collect()
}

struct Scene {
    list: AnimatedListController,
    runtime: Runtime,
    clock: Instant,
}

impl Scene {
    fn new(count: usize) -> Self {
        let list = AnimatedList::separated(
            count,
            |i, _| tile(ITEM + i as u64),
            |i, _| tile(SEPARATOR + i as u64),
            |i, _| tile(OUT_SEPARATOR + i as u64),
        );
        let controller = list.animation_controller();
        let runtime = Runtime::new(Directionality::new(TextDirection::Ltr, list).into()).unwrap();
        Self {
            list: controller,
            runtime,
            clock: Instant::now(),
        }
    }

    fn frame(&mut self, advance_ms: u64) {
        self.clock += Duration::from_millis(advance_ms);
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(600., 1800.)), self.clock)
            .unwrap();
    }

    fn order(&self) -> Vec<u64> {
        let tree = self.runtime.tree();
        let mut positions = Vec::new();
        for base in [ITEM, SEPARATOR, OUT_ITEM, OUT_SEPARATOR] {
            for ordinal in 0..16 {
                let key = base + ordinal;
                if let Some(bounds) = tree
                    .element_with_key(&Key::Value(key))
                    .and_then(|id| tree.element_bounds(id))
                {
                    assert_eq!(bounds.size.height, 100., "tile {key}");
                    positions.push((bounds.origin.y, key));
                }
            }
        }
        positions.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (slot, (y, _)) in positions.iter().enumerate() {
            assert_eq!(*y, 100. * slot as f32);
        }
        positions.into_iter().map(|(_, key)| key).collect()
    }

    fn assert_live(&self, count: usize) {
        assert_eq!(self.list.item_count(), count);
        assert_eq!(
            self.list.physical_item_count(),
            count.saturating_mul(2).saturating_sub(1)
        );
        assert_eq!(self.order(), alternating(count, ITEM, SEPARATOR));
    }

    fn remove(&self, logical: usize, label: u64, duration_ms: u64) {
        assert!(
            self.list
                .remove_at_with_builder_and_duration(
                    logical,
                    self.clock,
                    Duration::from_millis(duration_ms),
                    move |_| tile(OUT_ITEM + label),
                )
                .is_some()
        );
    }
}

#[test]
fn separators_and_items_follow_the_reference_edit_sequence() {
    let mut scene = Scene::new(2);
    scene.frame(0);
    scene.assert_live(2);

    for (index, total) in [(0, 3), (3, 4), (2, 5)] {
        let id = scene.list.insert(index, scene.clock);
        assert_eq!(scene.list.item_at(index).unwrap().id, id);
        scene.frame(0);
        scene.assert_live(total);
        scene.frame(301);
    }
    assert!(catch_unwind(AssertUnwindSafe(|| scene.list.insert(42, scene.clock))).is_err());

    scene.remove(0, 0, 100);
    scene.frame(0);
    let mut first = vec![OUT_ITEM, OUT_SEPARATOR];
    first.extend(alternating(4, ITEM, SEPARATOR));
    assert_eq!(scene.order(), first);
    scene.frame(101);
    scene.assert_live(4);

    scene.remove(3, 3, 100);
    scene.frame(0);
    let mut last = alternating(3, ITEM, SEPARATOR);
    last.extend([OUT_SEPARATOR + 2, OUT_ITEM + 3]);
    assert_eq!(scene.order(), last);
    scene.frame(101);
    scene.assert_live(3);

    scene.remove(1, 1, 100);
    scene.frame(0);
    assert_eq!(
        scene.order(),
        [ITEM, SEPARATOR, OUT_ITEM + 1, OUT_SEPARATOR + 1, ITEM + 1],
    );
    scene.frame(101);
    scene.assert_live(2);
    assert!(catch_unwind(AssertUnwindSafe(|| scene.list.remove(42, scene.clock))).is_err());
    assert!(scene.list.insert_all(0, 0, scene.clock).is_empty());
    scene.frame(0);
    scene.assert_live(2);

    for (index, total) in [(0, 4), (4, 6), (3, 8)] {
        assert_eq!(scene.list.insert_all(index, 2, scene.clock).len(), 2);
        scene.frame(0);
        scene.assert_live(total);
        scene.frame(301);
    }
    assert!(
        catch_unwind(AssertUnwindSafe(|| scene.list.insert_all(
            42,
            2,
            scene.clock
        )))
        .is_err()
    );

    assert_eq!(
        scene
            .list
            .remove_all_with_builder_and_duration(scene.clock, Duration::from_millis(100), |item| {
                tile(OUT_ITEM + item.index as u64)
            },)
            .len(),
        8
    );
    scene.frame(0);
    assert_eq!(scene.list.item_count(), 0);
    assert_eq!(scene.order(), alternating(8, OUT_ITEM, OUT_SEPARATOR));
    scene.frame(101);
    scene.assert_live(0);
    assert!(catch_unwind(AssertUnwindSafe(|| scene.list.remove(0, scene.clock))).is_err());

    scene.list.insert(0, scene.clock);
    scene.frame(301);
    scene.assert_live(1);
    scene.remove(0, 0, 100);
    scene.frame(0);
    assert_eq!(scene.order(), [OUT_ITEM]);
    scene.frame(101);
    scene.assert_live(0);
    assert!(scene.list.remove_all(scene.clock).is_empty());

    scene.list.insert(0, scene.clock);
    scene.frame(301);
    assert_eq!(
        scene
            .list
            .remove_all_with_builder_and_duration(
                scene.clock,
                Duration::from_millis(100),
                |_| tile(OUT_ITEM),
            )
            .len(),
        1
    );
    scene.frame(0);
    assert_eq!(scene.order(), [OUT_ITEM]);
    scene.frame(101);
    scene.assert_live(0);

    scene.list.insert_all(0, 2, scene.clock);
    scene.frame(0);
    scene.assert_live(2);
}

#[test]
fn the_live_tail_removes_its_preceding_separator_even_with_an_earlier_removal_pending() {
    let mut scene = Scene::new(3);
    scene.frame(0);
    scene.remove(0, 0, 10_000);
    scene.frame(50);
    assert_eq!(scene.list.physical_item_count(), 5);
    assert_eq!(scene.list.item_count(), 2);

    // Only two live items remain. Index 1 is their tail even though two
    // outgoing slots still appear before the pair.
    scene.remove(1, 2, 100);
    scene.frame(0);
    let has = |scene: &Scene, key| {
        scene
            .runtime
            .tree()
            .element_with_key(&Key::Value(key))
            .is_some()
    };
    for key in [OUT_ITEM, OUT_ITEM + 2, ITEM] {
        assert!(has(&scene, key));
    }
    assert!(!has(&scene, ITEM + 1));
    assert!(!has(&scene, ITEM + 2));
    assert_eq!(scene.list.item_count(), 1);
    assert_eq!(scene.list.physical_item_count(), 5);
    scene.frame(101);
    assert!(has(&scene, OUT_ITEM));
    assert!(!has(&scene, OUT_ITEM + 2));
    assert_eq!(scene.list.physical_item_count(), 3);
    scene.frame(10_000);
    scene.assert_live(1);
}

#[test]
fn a_separated_widget_keeps_the_supplied_live_controller() {
    let controller = AnimatedListController::new(2);
    let list = AnimatedList::separated(
        2,
        |index, _| tile(ITEM + index as u64),
        |index, _| tile(SEPARATOR + index as u64),
        |index, _| tile(OUT_SEPARATOR + index as u64),
    )
    .controller(controller.clone());
    let mut scene = Scene {
        list: list.animation_controller(),
        runtime: Runtime::new(Directionality::new(TextDirection::Ltr, list).into()).unwrap(),
        clock: Instant::now(),
    };
    scene.frame(0);
    scene.assert_live(2);
    assert_eq!(controller.item_count(), 2);
    assert_eq!(controller.physical_item_count(), 3);
    let id = controller.insert(1, scene.clock);
    scene.frame(0);
    scene.assert_live(3);
    assert_eq!(scene.list.item_at(1).unwrap().id, id);
}
