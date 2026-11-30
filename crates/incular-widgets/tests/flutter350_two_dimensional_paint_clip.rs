use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::{LayerKind, PaintCommand};
use incular_widgets::{
    ChildVicinity, ScrollController, TwoDimensionalChildDelegate, TwoDimensionalViewport, Widget,
    internal::WidgetTree,
};

const FIRST: Color = Color::BLACK;
const PARTIAL: Color = Color::rgba(220, 0, 0, 255);
const CACHE_ONLY: Color = Color::rgba(0, 0, 220, 255);

#[test]
fn viewport_clips_partial_pixels_and_does_not_paint_fully_cached_children() {
    let size = Size::new(300.0, 200.0);
    let h = ScrollController::new();
    let v = ScrollController::new();
    let delegate = TwoDimensionalChildDelegate::new(2, 2, |cell| {
        let color = if cell.y_index != 0 {
            CACHE_ONLY
        } else if cell.x_index == 0 {
            FIRST
        } else {
            PARTIAL
        };
        Some(Widget::box_(Size::new(200.0, 200.0), color))
    });
    let view = |behavior| {
        let mut grid =
            TwoDimensionalViewport::new(delegate.clone(), h.clone(), v.clone(), 200.0, 200.0);
        if behavior != Clip::HardEdge {
            grid.set_clip_behavior(behavior);
        }
        Widget::from(grid)
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(view(Clip::HardEdge)).unwrap();
    for behavior in [Clip::HardEdge, Clip::None, Clip::HardEdge] {
        tree.update(root, view(behavior)).unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let display = tree.try_paint().unwrap();

        let layer = tree
            .render_compositing_layer(root)
            .expect("grid owns a repaint layer");
        assert!(matches!(
            tree.compositor_layers().layer(layer),
            Some((LayerKind::Transform { transform, sampling: None }, _)) if transform.is_translation()
        ));
        let cached = tree
            .two_dimensional_child(root, ChildVicinity::new(0, 1))
            .unwrap();
        assert!(tree.render_compositing_layer(cached).is_none());
        let commands = display.commands();
        assert_eq!(
            commands.iter().any(
                |command| matches!(command, PaintCommand::PushClip { rect } if
                *rect == Rect::from_origin_size(Offset::ZERO, size))
            ),
            behavior == Clip::HardEdge
        );
        for painted in [FIRST, PARTIAL] {
            assert!(commands.iter().any(
                |command| matches!(command, PaintCommand::Rect { color, .. } if *color == painted)
            ));
        }
        assert!(!commands.iter().any(
            |command| matches!(command, PaintCommand::Rect { color, .. } if *color == CACHE_ONLY)
        ));
    }
}

#[test]
fn the_live_viewport_exposes_its_default_clip_axis_and_size_contract() {
    use incular_config::{Axis, AxisDirection};
    use incular_widgets::internal::RenderKind;

    let h = ScrollController::new().with_initial_scroll_offset(20.0);
    let v = ScrollController::new().with_initial_scroll_offset(10.0);
    let data = TwoDimensionalChildDelegate::new(6, 6, |_| {
        Some(Widget::box_(Size::new(200.0, 200.0), FIRST))
    });
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(TwoDimensionalViewport::new(data, h.clone(), v.clone(), 200.0, 200.0).into())
        .unwrap();
    let render = tree.render_id(root).unwrap();
    let Some(RenderKind::TwoDimensionalViewport { config }) = tree.render_object_kind(render)
    else {
        panic!("expected a grid viewport");
    };
    assert_eq!(config.clip_behavior(), Clip::HardEdge);
    assert_eq!(config.cache_extent(), 250.0);
    assert_eq!(
        config.axis_directions(),
        (AxisDirection::Right, AxisDirection::Down)
    );
    assert_eq!(config.main_axis(), Axis::Vertical);
    assert!(tree.two_dimensional_layout(root).is_none());

    let size = Size::new(800.0, 600.0);
    assert_eq!(
        tree.dry_layout_size(render, Constraints::loose(size)),
        Some(size)
    );
    tree.layout(Constraints::tight(size)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.try_paint().unwrap();
    assert_eq!((h.offset(), v.offset()), (20.0, 10.0));
    assert_eq!(tree.two_dimensional_layout(root).unwrap().size, size);
    assert!(tree.render_compositing_layer(root).is_some());
}
