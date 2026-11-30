//! Mounted geometry counterparts of widgets/sliver_main_axis_group_test.dart.
use std::{cell::Cell, rc::Rc};

use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, PaintCommand};
use incular_scroll::SliverConstraints;
use incular_widgets::{
    CustomScrollView, Directionality, ScrollController, Sliver, SliverLayout, SliverList,
    SliverMainAxisGroup, SliverToBoxAdapter, Widget,
    internal::{Key, RenderSliver, SliverChildId, WidgetTree},
};

#[derive(Clone, Copy)]
struct Frame {
    constraints: SliverConstraints,
    geometry: incular_scroll::SliverGeometry,
}

struct MeasuredSliver {
    source: Box<dyn Sliver>,
    latest: Rc<Cell<Option<Frame>>>,
}

struct MeasuredRender {
    inner: Box<dyn RenderSliver>,
    latest: Rc<Cell<Option<Frame>>>,
}

impl Sliver for MeasuredSliver {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.source.build(controller)
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(MeasuredRender {
            inner: self.source.create_render_sliver(controller, axis, reverse),
            latest: self.latest.clone(),
        })
    }
}

impl RenderSliver for MeasuredRender {
    fn use_group_placement_estimate(&mut self) {
        self.inner.use_group_placement_estimate();
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let out = self.inner.perform_layout(constraints);
        self.latest.set(Some(Frame {
            constraints,
            geometry: out.geometry,
        }));
        out
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        self.inner.set_child_extent(child, extent)
    }

    fn child_count(&self) -> Option<usize> {
        self.inner.child_count()
    }

    fn revision(&self) -> u64 {
        self.inner.revision()
    }
}

fn measure(source: impl Sliver + 'static) -> (Box<dyn Sliver>, Rc<Cell<Option<Frame>>>) {
    let latest = Rc::new(Cell::new(None));
    let sliver = MeasuredSliver {
        source: Box::new(source),
        latest: latest.clone(),
    };
    (Box::new(sliver), latest)
}

fn bounds(tree: &WidgetTree, group: u64, index: u64) -> Option<Rect> {
    let id = tree.element_with_key(&Key::Value(group * 100 + index))?;
    tree.element_bounds(id)
}

fn painted_bounds(display: &DisplayList, color: Color) -> Option<Rect> {
    let mut ancestors = vec![Transform::IDENTITY];
    for command in display.commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                ancestors.push(transform.then(*ancestors.last().unwrap()));
            }
            PaintCommand::PopTransform => {
                ancestors.pop();
            }
            PaintCommand::Rect { rect, color: ink } if *ink == color => {
                return Some(ancestors.last().unwrap().transform_rect_bbox(*rect));
            }
            _ => {}
        }
    }
    None
}

fn trial(axis: Axis, reverse: bool) {
    let size = Size::new(300., 600.);
    let viewport = Rect::from_origin_size(Offset::ZERO, size);
    let cross = if axis == Axis::Vertical { 300. } else { 600. };
    let create = |group: u64, extent| {
        SliverList::builder(20, move |index| {
            let (w, h) = match axis {
                Axis::Horizontal => (extent, cross),
                Axis::Vertical => (cross, extent),
            };
            Widget::box_(
                Size::new(w, h),
                Color::rgba(100 + group as u8, index as u8, 0, 255),
            )
            .with_key(group * 100 + index as u64)
        })
    };
    let (first, first_frame) = measure(create(0, 300.));
    let (second, second_frame) = measure(create(1, 200.));
    let (group, group_frame) = measure(SliverMainAxisGroup::new([first, second]));
    let controller = ScrollController::new();
    let view = CustomScrollView::new([group])
        .controller(controller.clone())
        .scroll_direction(axis)
        .reverse(reverse);
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, view).into())
        .unwrap();
    let base = incular_core::time::Instant::now();
    let paint_frame = |tree: &mut WidgetTree, millis| {
        tree.update_compositor(base + std::time::Duration::from_millis(millis))
            .unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        tree.paint()
    };
    let initial_display = paint_frame(&mut tree, 0);
    let rect = |main, extent| {
        let (x, y, w, h) = if axis == Axis::Vertical {
            (0., main, cross, extent)
        } else {
            (main, 0., extent, cross)
        };
        Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
    };
    let visible = |tree: &WidgetTree, group, index| {
        bounds(tree, group, index).filter(|rect| rect.intersects(viewport))
    };
    let leading = if axis == Axis::Vertical && reverse {
        300.
    } else {
        0.
    };
    assert_eq!(controller.offset(), 0.);
    assert_eq!(visible(&tree, 0, 0), Some(rect(leading, 300.)));
    assert_eq!(
        painted_bounds(&initial_display, Color::rgba(100, 0, 0, 255)),
        Some(rect(leading, 300.)),
        "first frame painted the leading tile at the wrong offset"
    );
    if axis == Axis::Vertical {
        assert_eq!(visible(&tree, 0, 1), Some(rect(300. - leading, 300.)));
    } else {
        assert!(visible(&tree, 0, 1).is_none());
    }
    assert!(visible(&tree, 0, 2).is_none());
    assert!(visible(&tree, 1, 0).is_none());

    assert!(controller.jump_to(5700.));
    let mut display = paint_frame(&mut tree, 16);
    assert_eq!(controller.offset(), 5700.);
    assert!(visible(&tree, 0, 18).is_none());
    assert_eq!(visible(&tree, 0, 19), Some(rect(leading, 300.)));
    if axis == Axis::Vertical {
        assert_eq!(
            visible(&tree, 1, 0),
            Some(rect(if reverse { 100. } else { 300. }, 200.))
        );
    } else {
        assert!(visible(&tree, 1, 0).is_none());
        assert!(controller.jump_to(6000.));
        display = paint_frame(&mut tree, 32);
        assert!(visible(&tree, 0, 19).is_none());
        assert_eq!(
            visible(&tree, 1, 0),
            Some(rect(if reverse { 100. } else { 0. }, 200.))
        );
    }

    let first = first_frame.get().unwrap();
    let second = second_frame.get().unwrap();
    let group = group_frame.get().unwrap();
    assert_eq!(first.geometry.scroll_extent, 6000.);
    assert_eq!(second.geometry.scroll_extent, 4000.);
    assert_eq!(
        first.geometry.layout_extent,
        if axis == Axis::Vertical { 300. } else { 0. }
    );
    assert_eq!(second.geometry.layout_extent, 300.);
    assert_eq!(
        first.constraints.scroll_offset,
        if axis == Axis::Vertical { 5700. } else { 6000. }
    );
    assert_eq!(second.constraints.scroll_offset, 0.);
    assert_eq!(group.geometry.scroll_extent, 10_000.);
    assert!(group.geometry.has_visual_overflow);
    assert_eq!(
        painted_bounds(&display, Color::rgba(101, 0, 0, 255)),
        visible(&tree, 1, 0),
        "paint and layout disagree after the jump"
    );
}

#[test]
fn vertical_group_preserves_the_visible_item_geometry() {
    trial(Axis::Vertical, false);
}

#[test]
fn reverse_vertical_group_preserves_the_visible_item_geometry() {
    trial(Axis::Vertical, true);
}

#[test]
fn horizontal_group_preserves_the_visible_item_geometry() {
    trial(Axis::Horizontal, false);
}

#[test]
fn reverse_horizontal_group_preserves_the_visible_item_geometry() {
    trial(Axis::Horizontal, true);
}

#[test]
fn sliver_group_offsets_children_in_window_coordinates() {
    let controller = ScrollController::new();
    let group = SliverMainAxisGroup::new([
        Box::new(SliverToBoxAdapter::new(
            Widget::box_(Size::new(300., 30.), Color::WHITE).with_key(1_u64),
        )) as Box<dyn Sliver>,
        Box::new(SliverToBoxAdapter::new(
            Widget::box_(Size::new(300., 20.), Color::BLACK).with_key(2_u64),
        )),
    ]);
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomScrollView::new([Box::new(group) as Box<dyn Sliver>])
            .controller(controller)
            .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(Size::new(300., 600.)))
        .unwrap();
    let first = bounds(&tree, 0, 1).unwrap();
    let second = bounds(&tree, 0, 2).unwrap();
    assert_eq!(first.origin, Offset::ZERO);
    assert_eq!(second.origin, Offset::new(0., first.size.height));
    let display = tree.paint();
    assert_eq!(painted_bounds(&display, Color::WHITE), Some(first));
    assert_eq!(painted_bounds(&display, Color::BLACK), Some(second));
}
