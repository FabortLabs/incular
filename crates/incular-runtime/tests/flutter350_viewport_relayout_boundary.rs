//! Mounted counterpart of the fixed viewport offsets and parent layout watcher.

use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomSingleChildLayout, Directionality, KeepAlive, ListView, ScrollController,
    SingleChildLayoutDelegate, SizedBox, Sliver, SliverToBoxAdapter, Viewport, Widget,
};

const SURFACE: Size = Size {
    width: 800.,
    height: 600.,
};

struct LayoutWatcher(Rc<Cell<u32>>);

impl SingleChildLayoutDelegate for LayoutWatcher {
    fn get_size(&self, _: Constraints) -> Size {
        SURFACE
    }

    fn get_constraints_for_child(&self, _: Constraints) -> Constraints {
        Constraints::tight(SURFACE)
    }

    fn get_position_for_child(&self, _: Size, _: Size) -> Offset {
        self.0.set(self.0.get() + 1);
        Offset::ZERO
    }

    fn should_relayout(&self, _: &Self) -> bool {
        false
    }
}

fn viewport(controller: &ScrollController, height: f32, anchor: f32, reverse: bool) -> Widget {
    let box_ = Widget::from(SizedBox::from_size(Size::new(100., height))).with_key("box");
    Viewport::new([Box::new(SliverToBoxAdapter::new(box_)) as Box<dyn Sliver>])
        .controller(controller.clone())
        .anchor(anchor)
        .reverse(reverse)
        .into()
}

fn viewport_updates() -> Vec<(Offset, u32)> {
    let controller = ScrollController::new();
    let layouts = Rc::new(Cell::new(0));
    let initial = viewport(&controller, 400., 0., false).with_key("viewport");
    let mut runtime =
        Runtime::new(CustomSingleChildLayout::new(LayoutWatcher(layouts.clone()), initial).into())
            .unwrap();
    let start = Instant::now();
    let mut observed = Vec::new();
    let mut pump = |runtime: &mut Runtime| {
        runtime
            .run_frame_at(Constraints::tight(SURFACE), start)
            .unwrap();
        let tree = runtime.tree();
        let id = tree.element_with_key(&"box".into()).unwrap();
        let bounds = tree.element_bounds(id).unwrap();
        assert_eq!(bounds.size.width, 800.);
        let center = bounds.origin + Offset::new(bounds.size.width / 2., bounds.size.height / 2.);
        observed.push((center, layouts.get()));
    };
    assert_eq!(layouts.get(), 0);
    pump(&mut runtime);

    let id = runtime.tree().element_with_key(&"viewport".into()).unwrap();
    let replace_viewport = |runtime: &mut Runtime, anchor, reverse| {
        runtime
            .schedule_update(
                id,
                viewport(&controller, 300., anchor, reverse).with_key("viewport"),
            )
            .unwrap();
    };
    replace_viewport(&mut runtime, 0., false);
    pump(&mut runtime);
    assert_eq!(
        runtime.tree().element_with_key(&"viewport".into()),
        Some(id)
    );

    assert!(controller.jump_to(20.));
    pump(&mut runtime);
    assert!(controller.jump_to(-20.));
    pump(&mut runtime);

    replace_viewport(&mut runtime, 20. / 600., false);
    pump(&mut runtime);
    replace_viewport(&mut runtime, 20. / 600., true);
    pump(&mut runtime);

    observed
}

#[test]
fn changing_viewport_child_offset_anchor_and_direction_updates_geometry() {
    let centers = viewport_updates()
        .into_iter()
        .map(|(center, _)| center)
        .collect::<Vec<_>>();
    assert_eq!(
        centers,
        [200., 150., 130., 170., 190., 410.].map(|y| Offset::new(400., y))
    );
}

#[test]
fn changing_viewport_child_offset_anchor_and_direction_does_not_relayout_tight_parent() {
    let layout_counts = viewport_updates()
        .into_iter()
        .map(|(_, layouts)| layouts)
        .collect::<Vec<_>>();
    assert_eq!(layout_counts, [1; 6]);
}

#[test]
fn a_boundary_dirtied_while_its_row_is_parked_lays_out_when_the_row_returns() {
    let outside = ScrollController::new();
    let inside = ScrollController::new();
    let height = Rc::new(Cell::new(300.));
    let inner = {
        let inside = inside.clone();
        let height = height.clone();
        move || viewport(&inside, height.get(), 0., false).with_key("inner")
    };
    let list = ListView::builder(8, {
        let inner = inner.clone();
        move |index| -> Widget {
            if index == 0 {
                KeepAlive::new(true, SizedBox::from_size(SURFACE).child(inner())).into()
            } else {
                SizedBox::from_size(SURFACE).into()
            }
        }
    })
    .item_extent(SURFACE.height)
    .cache_extent(0.)
    .controller(outside.clone());
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, list).into()).unwrap();
    let start = Instant::now();
    let pump = |runtime: &mut Runtime| {
        runtime
            .run_frame_at(Constraints::tight(SURFACE), start)
            .unwrap();
    };
    let box_height = |runtime: &Runtime| {
        let tree = runtime.tree();
        let id = tree.element_with_key(&"box".into()).unwrap();
        tree.element_layout_size(id).unwrap().height
    };
    pump(&mut runtime);
    let id = runtime.tree().element_with_key(&"inner".into()).unwrap();
    assert_eq!(box_height(&runtime), 300.);

    assert!(outside.jump_to(1_200.));
    pump(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&"inner".into()), Some(id));

    height.set(180.);
    runtime.schedule_update(id, inner()).unwrap();
    pump(&mut runtime);
    assert_eq!(box_height(&runtime), 300., "parked rows stay out of layout");

    assert!(outside.jump_to(0.));
    pump(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&"inner".into()), Some(id));
    assert_eq!(box_height(&runtime), 180.);
}
