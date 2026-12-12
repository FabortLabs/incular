use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::{LayerKind, PaintCommand};
use incular_widgets::{
    ChildVicinity, ScrollController, TwoDimensionalChildDelegate, TwoDimensionalViewport,
    TwoDimensionalViewportParentData, Widget, internal::WidgetTree,
};

const FIRST: Color = Color::BLACK;
const PARTIAL: Color = Color::rgba(220, 0, 0, 255);
const CACHE_ONLY: Color = Color::rgba(0, 0, 220, 255);

#[test]
fn unlaid_parent_data_is_unassigned_and_formats_explicit_offsets() {
    let empty = TwoDimensionalViewportParentData::default();
    assert_eq!(empty.vicinity, None);
    assert_eq!(
        (empty.layout_offset, empty.paint_offset, empty.visible),
        (None, None, None)
    );
    let data = TwoDimensionalViewportParentData {
        vicinity: Some(ChildVicinity::new(10, 10)),
        layout_offset: Some(Offset::new(20., 20.)),
        paint_offset: Some(Offset::new(20., 20.)),
        ..empty
    };
    assert_eq!(
        data.to_string(),
        "vicinity=(xIndex: 10, yIndex: 10); layoutOffset=Offset(20.0, 20.0); paintOffset=Offset(20.0, 20.0); not visible; "
    );
    assert_eq!(data.visible, None);
}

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
        let display = tree.try_paint().unwrap().expanded();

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
        let layout = tree.two_dimensional_layout(root).unwrap();
        let first_data = layout
            .child(ChildVicinity::new(0, 0))
            .unwrap()
            .parent_data();
        assert_eq!(first_data.visible, Some(true));
        assert_eq!(first_data.paint_offset, Some(Offset::ZERO));
        let cache_data = layout
            .child(ChildVicinity::new(0, 1))
            .unwrap()
            .parent_data();
        assert_eq!(cache_data.visible, Some(false));
        assert_eq!(cache_data.paint_offset, Some(Offset::new(0., 200.)));
        assert_eq!(cache_data.layout_offset, cache_data.paint_offset);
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

#[test]
fn viewport_reports_configured_startup_offsets_and_only_committed_geometry() {
    use std::{cell::Cell, rc::Rc};

    use incular_config::{Axis, AxisDirection};
    let builds = Rc::new(Cell::new(0));
    let data = TwoDimensionalChildDelegate::new(6, 6, {
        let builds = builds.clone();
        move |vicinity| {
            builds.set(builds.get() + 1);
            Some(vicinity)
        }
    });
    let h = ScrollController::new().with_initial_scroll_offset(20.);
    let v = ScrollController::new().with_initial_scroll_offset(10.);
    let mut view = TwoDimensionalViewport::new(data, h.clone(), v.clone(), 200., 200.);
    assert_eq!(view.clip_behavior(), Clip::HardEdge);
    assert_eq!(view.cache_extent(), 250.);
    assert_eq!(view.main_axis(), Axis::Vertical);
    assert_eq!(
        view.axis_directions(),
        (AxisDirection::Right, AxisDirection::Down)
    );
    assert_eq!(view.horizontal_controller(), h);
    assert_eq!(view.vertical_controller(), v);
    assert_eq!(h.pending_initial_pixel_offset(), Some(20.));
    assert_eq!(v.pending_initial_pixel_offset(), Some(10.));
    assert_eq!((h.offset(), v.offset()), (0., 0.));
    assert_eq!(
        (view.delegate().row_count(), view.delegate().column_count()),
        (6, 6)
    );
    assert_eq!(view.viewport_dimension(), None);
    assert_eq!(builds.get(), 0);

    let size = Size::new(800., 600.);
    let layout = view.layout(size).unwrap();
    assert_eq!(view.viewport_dimension(), Some(size));
    assert_eq!((h.offset(), v.offset()), (20., 10.));
    assert_eq!(
        layout.child(ChildVicinity::new(0, 0)).unwrap().paint_offset,
        Offset::new(-20., -10.)
    );
    assert!(builds.get() > 0);

    let smaller = Size::new(320., 240.);
    assert_eq!(view.layout(smaller).unwrap().size, smaller);
    assert_eq!(view.viewport_dimension(), Some(smaller));

    let mut host = WidgetTree::new();
    let owner = TwoDimensionalViewport::new(
        TwoDimensionalChildDelegate::new(1, 1, move |_| Some(Widget::box_(smaller, FIRST))),
        h.clone(),
        ScrollController::new(),
        200.,
        200.,
    );
    host.mount(owner.into()).unwrap();
    host.layout(Constraints::tight(size)).unwrap();
    assert!(view.layout(Size::new(300., 300.)).is_err());
    assert_eq!(view.viewport_dimension(), Some(smaller));
}
