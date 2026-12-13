//! Actual adapter layout and paint placement in Flutter's basic RenderViewport cases.
use std::time::Instant;

use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_scroll::{ScrollController, SliverGrowthDirection};
use incular_widgets::{
    Directionality, SliverToBoxAdapter, Viewport, Widget,
    internal::{Key, WidgetTree},
};

#[path = "common/sliver_observation.rs"]
mod sliver_observation;
use sliver_observation::{SliverObservation, observed};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const PORT: Key = Key::Value(687_000);

fn key(index: usize) -> Key {
    Key::Value(687_001 + index as u64)
}

fn fixture(axis: Axis) -> (WidgetTree, ScrollController, [SliverObservation; 5]) {
    let position = ScrollController::new();
    let mut slivers = Vec::new();
    let observations = std::array::from_fn(|index| {
        let preferred = axis.size(400., 100.);
        let (sliver, observation) = observed(SliverToBoxAdapter::new(
            Widget::box_(preferred, Color::WHITE).with_key(key(index)),
        ));
        slivers.push(sliver);
        observation
    });
    let widget = Viewport::new(slivers)
        .axis_direction(axis)
        .controller(position.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, Widget::from(widget).with_key(PORT)).into())
        .unwrap();
    frame(&mut tree);
    (tree, position, observations)
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
}

fn bounds(tree: &WidgetTree, key: &Key) -> Rect {
    tree.element_bounds(tree.element_with_key(key).unwrap())
        .unwrap()
}

#[test]
fn rightward_viewport_distinguishes_adapter_paint_origins_from_mounted_box_origins() {
    let (mut tree, position, slivers) = fixture(Axis::Horizontal);
    assert_eq!(
        bounds(&tree, &PORT),
        Rect::from_origin_size(Offset::ZERO, VIEW)
    );
    for (pixels, origins) in [
        (0., [0., 400., 800., 1200., 1600.]),
        (200., [0., 200., 600., 1000., 1400.]),
        (600., [0., 0., 200., 600., 1000.]),
        (900., [0., 0., 0., 300., 700.]),
    ] {
        if pixels > 0. {
            assert!(position.jump_to(pixels));
            frame(&mut tree);
        }
        for (index, expected) in origins.into_iter().enumerate() {
            let sample = slivers[index].get().unwrap();
            let rect = bounds(&tree, &key(index));
            assert_eq!(
                rect,
                Rect::from_origin_size(
                    Offset::new(index as f32 * 400. - pixels, 0.),
                    Size::new(400., 600.)
                )
            );
            assert_eq!(
                rect.origin.x - sample.local_child + sample.constraints.scroll_offset,
                expected
            );
            assert_eq!(
                sample.placement,
                incular_widgets::internal::SliverChildPlacement::Flow
            );
        }
    }
    assert_eq!(
        tree.hit_test(Offset::new(150., 450.)),
        tree.render_id(tree.element_with_key(&key(2)).unwrap())
    );
}

#[test]
fn downward_viewport_matches_the_geometry_printed_in_the_reference_tree() {
    let (mut tree, position, slivers) = fixture(Axis::Vertical);
    assert_eq!(
        bounds(&tree, &PORT),
        Rect::from_origin_size(Offset::ZERO, VIEW)
    );
    for (index, (remaining_paint, remaining_cache, paint, cache, overflow)) in [
        (600., 850., 400., 400., false),
        (200., 450., 200., 400., true),
        (0., 50., 0., 50., true),
        (0., 0., 0., 0., true),
        (0., 0., 0., 0., true),
    ]
    .into_iter()
    .enumerate()
    {
        let sample = slivers[index].get().unwrap();
        let c = sample.constraints;
        assert_eq!(c.axis, Axis::Vertical);
        assert!(!c.reverse);
        assert_eq!(c.growth_direction, SliverGrowthDirection::Forward);
        assert_eq!((c.scroll_offset, c.cache_origin, c.overlap), (0., 0., 0.));
        assert_eq!(c.preceding_scroll_extent, index as f32 * 400.);
        assert_eq!(
            (c.viewport_main_axis_extent, c.cross_axis_extent),
            (600., 800.)
        );
        assert_eq!(
            (c.remaining_paint_extent, c.remaining_cache_extent),
            (remaining_paint, remaining_cache)
        );
        assert_eq!(
            (
                sample.geometry.scroll_extent,
                sample.geometry.max_paint_extent
            ),
            (400., 400.)
        );
        assert_eq!(
            (sample.geometry.paint_extent, sample.geometry.cache_extent),
            (paint, cache)
        );
        assert_eq!(sample.geometry.visible, paint > 0.);
        assert_eq!(sample.geometry.has_visual_overflow, overflow);
        assert_eq!(sample.local_child, 0.);
    }
    for pixels in [0., 200., 600., 900.] {
        if pixels > 0. {
            assert!(position.jump_to(pixels));
            frame(&mut tree);
        }
        for index in 0..5 {
            assert_eq!(
                bounds(&tree, &key(index)),
                Rect::from_origin_size(
                    Offset::new(0., index as f32 * 400. - pixels),
                    Size::new(800., 400.)
                )
            );
        }
    }
    assert_eq!(
        tree.hit_test(Offset::new(130., 150.)),
        tree.render_id(tree.element_with_key(&key(2)).unwrap())
    );
}

#[test]
fn viewport_diagnostics_read_the_live_axis_offset_and_center_without_subscribing() {
    use incular_core::{DiagnosticsSerializationOptions, reactivity::TrackingGuard};
    use incular_widgets::ViewportOffset;
    use std::{cell::Cell, collections::BTreeMap, rc::Rc};

    let properties = |tree: &WidgetTree| {
        let id = tree.element_with_key(&PORT).unwrap();
        let snapshot = tree.element_diagnostics(id).unwrap();
        snapshot
            .properties()
            .iter()
            .filter_map(|property| {
                let json = property.to_json(DiagnosticsSerializationOptions::default(), &());
                Some((
                    json["name"].as_str()?.to_owned(),
                    json["description"].as_str()?.to_owned(),
                ))
            })
            .collect::<BTreeMap<_, _>>()
    };
    let (mut tree, position, _) = fixture(Axis::Vertical);
    let first = properties(&tree);
    assert!(first["renderObject"].starts_with("RenderViewport"));
    for (name, value) in [
        ("axisDirection", "down"),
        ("crossAxisDirection", "right"),
        ("anchor", "0"),
        ("centerSliver", "0"),
        ("scrollOffset", "0"),
    ] {
        assert_eq!(first[name], value, "{name}");
    }
    assert!(position.jump_to(900.));
    frame(&mut tree);
    let after = properties(&tree);
    assert_eq!(after["renderObject"], first["renderObject"]);
    assert_eq!(after["scrollOffset"], "900");

    let fixed = ViewportOffset::fixed(-25.);
    let scene = Directionality::new(
        TextDirection::Rtl,
        Widget::from(
            Viewport::new([Box::new(SliverToBoxAdapter::new(Widget::box_(
                Size::new(800., 150.),
                Color::WHITE,
            ))) as Box<dyn incular_widgets::Sliver>])
            .anchor(0.5)
            .offset(fixed),
        )
        .with_key(PORT),
    );
    let mut anchored = WidgetTree::new();
    anchored.mount(scene.into()).unwrap();
    frame(&mut anchored);
    let reads = Rc::new(Cell::new(0));
    let observed = reads.clone();
    let _track = TrackingGuard::enter(move |_| observed.set(observed.get() + 1));
    let snapshot = properties(&anchored);
    assert_eq!(reads.get(), 0, "inspecting a view must not subscribe");
    for (name, value) in [
        ("axisDirection", "down"),
        ("crossAxisDirection", "left"),
        ("anchor", "0.5"),
        ("centerSliver", "0"),
        ("scrollOffset", "-25"),
        ("fixedOffset", "true"),
    ] {
        assert_eq!(snapshot[name], value, "{name}");
    }
}
