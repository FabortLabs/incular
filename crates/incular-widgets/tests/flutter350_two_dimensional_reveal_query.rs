use incular_config::{Axis, Constraints};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_widgets::{
    CacheExtentStyle, ChildVicinity, GlobalKey, RevealedOffset, ScrollController, Scrollable,
    TwoDimensionalChildDelegate, TwoDimensionalViewport, Widget, internal::WidgetTree,
};

fn rect(x: f32, y: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(200.0, 200.0))
}

#[test]
fn a_grid_reveal_queries_the_requested_axis_or_defaults_to_its_main_axis() {
    let h = ScrollController::new();
    let v = ScrollController::new();
    let key = GlobalKey::new();
    let data = TwoDimensionalChildDelegate::new(6, 6, move |vicinity| {
        let child = Widget::box_(Size::new(200.0, 200.0), Color::WHITE);
        Some(if vicinity == ChildVicinity::new(5, 5) {
            child.with_key(key)
        } else {
            child
        })
    });
    let view = |main_axis| {
        let mut viewport =
            TwoDimensionalViewport::new(data.clone(), h.clone(), v.clone(), 200.0, 200.0);
        viewport.set_cache_extent(500.0, CacheExtentStyle::Pixels);
        viewport.set_main_axis(main_axis);
        Widget::from(viewport)
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(view(Axis::Vertical)).unwrap();
    let vertical = RevealedOffset {
        offset: 600.0,
        rect: rect(1000.0, 400.0),
    };
    let horizontal = RevealedOffset {
        offset: 400.0,
        rect: rect(600.0, 1000.0),
    };

    for (main_axis, default) in [(Axis::Vertical, vertical), (Axis::Horizontal, horizontal)] {
        tree.update(root, view(main_axis)).unwrap();
        tree.layout(Constraints::tight(Size::new(800.0, 600.0)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let target = tree.element_with_key(&key.into()).unwrap();
        assert_eq!(tree.element_bounds(target), Some(rect(1000.0, 1000.0)));
        assert_eq!(
            Scrollable::get_offset_to_reveal_with_axis(&tree, target, 1.0, None, Axis::Vertical),
            Some(vertical)
        );
        assert_eq!(
            Scrollable::get_offset_to_reveal_with_axis(&tree, target, 1.0, None, Axis::Horizontal),
            Some(horizontal)
        );
        assert_eq!(
            Scrollable::get_offset_to_reveal(&tree, target, 1.0, None),
            Some(default)
        );
        assert_eq!((h.offset(), v.offset()), (0.0, 0.0));
    }
}
