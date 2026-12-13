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

    fn tick(&mut self, now: incular_core::time::Instant) -> bool {
        self.inner.tick(now)
    }

    fn is_animating(&self) -> bool {
        self.inner.is_animating()
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.inner.set_reduced_motion(reduced);
    }

    fn scroll_layout_dependency(&self) -> incular_widgets::internal::SliverScrollDependency {
        self.inner.scroll_layout_dependency()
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
    for command in display.expanded().commands() {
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

#[test]
fn nested_groups_only_build_the_cache_window_and_one_extent_sample_offscreen() {
    let counts = Rc::new([Cell::new(0), Cell::new(0), Cell::new(0)]);
    let mut traces = Vec::new();
    let groups = (0..3)
        .map(|group| {
            let counts = counts.clone();
            let list = SliverList::builder(100, move |_| {
                counts[group].set(counts[group].get() + 1);
                incular_widgets::SizedBox::square(50.)
            });
            let (group, observed) =
                measure(SliverMainAxisGroup::new(
                    [Box::new(list) as Box<dyn Sliver>],
                ));
            traces.push(observed);
            group
        })
        .collect::<Vec<_>>();
    let mut tree = WidgetTree::new();
    tree.mount(CustomScrollView::new(groups).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = tree.paint();
    assert_eq!(counts.each_ref().map(Cell::get), [17, 1, 1]);
    assert_eq!(traces[0].get().unwrap().geometry.cache_extent, 850.);
}

struct PaintTrace(usize, Rc<std::cell::RefCell<Vec<usize>>>);

impl incular_widgets::CustomPainter for PaintTrace {
    fn paint(&self, size: Size) -> DisplayList {
        self.1.borrow_mut().push(self.0);
        let mut canvas = incular_rendering::Canvas::default();
        canvas.rect(Rect::from_origin_size(Offset::ZERO, size), Color::WHITE);
        canvas.finish()
    }

    fn should_repaint(&self, _: &Self) -> bool {
        false
    }
}

#[test]
fn grouped_adapter_painters_skip_children_outside_the_visible_window() {
    let trace = Rc::new(std::cell::RefCell::new(Vec::new()));
    let adapters = [1000., 400., 500., 300.]
        .into_iter()
        .enumerate()
        .map(|(i, height)| {
            Box::new(SliverToBoxAdapter::new(
                incular_widgets::CustomPaint::from_painter(
                    Size::new(300., height),
                    PaintTrace(i, trace.clone()),
                ),
            )) as Box<dyn Sliver>
        });
    let group = SliverMainAxisGroup::new(adapters);
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomScrollView::new([Box::new(group) as Box<dyn Sliver>])
            .controller(controller.clone())
            .into(),
    )
    .unwrap();
    let now = incular_core::time::Instant::now();
    let frame = |tree: &mut WidgetTree, ms| {
        tree.update_compositor(now + std::time::Duration::from_millis(ms))
            .unwrap();
        tree.layout(Constraints::tight(Size::new(300., 600.)))
            .unwrap();
        let _ = tree.paint();
    };
    frame(&mut tree, 0);
    assert_eq!(*trace.borrow(), [0]);
    trace.borrow_mut().clear();
    assert!(controller.jump_to(1000.));
    frame(&mut tree, 16);
    assert_eq!(controller.offset(), 1000.);
    assert_eq!(*trace.borrow(), [1, 2]);
}

#[test]
fn taps_reach_the_correct_lazy_child_before_and_after_crossing_groups() {
    use incular_core::PointerPhase;
    use incular_gestures::PointerEvent;
    use incular_widgets::{GestureDetector, PointerDeviceKind};
    let clicked = Rc::new(Cell::new(None));
    let scroll = ScrollController::new();
    let build = |selected: (u64, u64)| -> Widget {
        let lists = [(0, 300.), (1, 100.)].map(|(group, height)| {
            let clicked = clicked.clone();
            Box::new(SliverList::builder(20, move |index| {
                let index = index as u64;
                let tile = Widget::box_(Size::new(300., height), Color::WHITE);
                let tile = if (group, index) == selected {
                    let clicked = clicked.clone();
                    GestureDetector::new(tile)
                        .on_tap(move || clicked.set(Some((group, index))))
                        .into()
                } else {
                    tile
                };
                tile.with_key(group * 100 + index)
            })) as Box<dyn Sliver>
        });
        let group = Box::new(SliverMainAxisGroup::new(lists)) as Box<dyn Sliver>;
        Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new([group]).controller(scroll.clone()),
        )
        .into()
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(build((0, 0))).unwrap();
    let size = Constraints::tight(Size::new(300., 600.));
    let start = incular_core::time::Instant::now();
    let tap = |tree: &mut WidgetTree, group, index, millis: u64| {
        let rect = bounds(tree, group, index).unwrap_or_else(|| {
            panic!(
                "group {group}, tile {index} missing at {}: {:?}",
                scroll.offset(),
                tree.sliver_viewport_diagnostics()
            )
        });
        let position = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
        for (step, phase) in [(0, PointerPhase::Down), (1, PointerPhase::Up)] {
            tree.dispatch_pointer_gesture_in_window(
                0,
                1,
                PointerDeviceKind::Touch,
                PointerEvent {
                    pointer: 1,
                    position,
                    phase,
                    time: start + std::time::Duration::from_millis(millis + step),
                },
            );
        }
    };
    let frame = |tree: &mut WidgetTree, time| {
        tree.update_compositor(start + std::time::Duration::from_millis(time))
            .unwrap();
        tree.layout(size).unwrap();
        let _ = tree.paint();
    };
    frame(&mut tree, 0);
    tap(&mut tree, 0, 0, 1);
    assert_eq!(clicked.take(), Some((0, 0)));
    tree.update(root, build((1, 2))).unwrap();
    assert!(scroll.jump_to(6000.));
    frame(&mut tree, 16);
    frame(&mut tree, 17);
    assert_eq!(scroll.offset(), 6000.);
    tap(&mut tree, 1, 2, 20);
    assert_eq!(clicked.get(), Some((1, 2)));
}

#[test]
fn grouped_semantics_visit_cached_children_in_logical_sliver_order() {
    use incular_semantics::SemanticNodeId;
    use incular_widgets::{Semantics, SizedBox};

    let scroll = ScrollController::new();
    let adapters = [200, 300, 500, 400].into_iter().map(|height| {
        Box::new(SliverToBoxAdapter::new(
            Semantics::new(SizedBox::new().height(height as f32))
                .container(true)
                .label(format!("sliver-{height}")),
        )) as Box<dyn Sliver>
    });
    let group = Box::new(SliverMainAxisGroup::new(adapters)) as Box<dyn Sliver>;
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomScrollView::new([group])
            .controller(scroll.clone())
            .into(),
    )
    .unwrap();
    let size = Constraints::tight(Size::new(300., 600.));
    let start = incular_core::time::Instant::now();
    let frame = |tree: &mut WidgetTree, time| {
        tree.update_compositor(start + std::time::Duration::from_millis(time))
            .unwrap();
        tree.layout(size).unwrap();
        let _ = tree.paint();
        tree.update_semantics();
    };
    frame(&mut tree, 0);
    assert!(scroll.jump_to(450.));
    frame(&mut tree, 16);
    assert_eq!(scroll.offset(), 450.);
    fn visit(
        tree: &incular_semantics::SemanticsTree,
        nodes: &[SemanticNodeId],
        names: &mut Vec<String>,
    ) {
        for id in nodes {
            let node = tree.node(*id).unwrap();
            if let Some(name) = node
                .label
                .as_ref()
                .filter(|label| label.starts_with("sliver-"))
            {
                names.push(name.clone());
            }
            visit(tree, &node.children, names);
        }
    }
    let mut names = Vec::new();
    let semantics = tree.semantics();
    visit(semantics, semantics.roots(), &mut names);
    assert_eq!(names, ["sliver-300", "sliver-500", "sliver-400"]);
}

#[test]
fn returning_the_tail_adapter_to_view_keeps_cache_origin_through_a_pinned_header() {
    use incular_widgets::{PinnedHeaderSliver, SizedBox};
    let scroll = ScrollController::new();
    let (list, last_layout) = measure(SliverList::builder(100, |_| SizedBox::square(50.)));
    let group = Box::new(SliverMainAxisGroup::new([
        Box::new(PinnedHeaderSliver::new(SizedBox::new().height(500.))) as Box<dyn Sliver>,
        list,
        Box::new(SliverToBoxAdapter::new(
            Widget::from(SizedBox::square(50.)).with_key(900_u64),
        )),
    ])) as Box<dyn Sliver>;
    let size = Size::new(800., 600.);
    let view = Rect::from_origin_size(Offset::ZERO, size);
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomScrollView::new([group])
            .controller(scroll.clone())
            .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    let visible =
        |tree: &WidgetTree| bounds(tree, 9, 0).is_some_and(|bounds| bounds.intersects(view));
    for step in 1..=12 {
        if visible(&tree) {
            break;
        }
        scroll.jump_to((step as f32 * 500.).min(scroll.max_offset()));
        tree.layout(Constraints::tight(size)).unwrap();
    }
    assert!(visible(&tree), "tail sliver remains outside the viewport");
    let children = last_layout.get().unwrap();
    assert_eq!(children.constraints.cache_origin, -250.);
    assert_eq!(children.constraints.remaining_cache_extent, 1100.);
}

fn advance_frame(
    tree: &mut WidgetTree,
    size: Size,
    base: incular_core::time::Instant,
    ms: u64,
) -> DisplayList {
    tree.update_compositor(base + std::time::Duration::from_millis(ms))
        .unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    tree.paint()
}

#[test]
fn grouped_persistent_headers_respect_the_trailing_boundary_at_both_extents() {
    use incular_widgets::{SizedBox, SliverHeaderScrollBehavior, SliverPersistentHeader};
    for minimum in [60., 40.] {
        let scroll = ScrollController::new();
        let size = Size::new(300., 600.);
        let ink = Color::rgba(26, 70, 90, 255);
        let header = move || Widget::box_(Size::new(300., 60.), ink).with_key(91_u64);
        let (pinned, observed) = if minimum == 60. {
            measure(SliverPersistentHeader::new(60., header()).pinned(true))
        } else {
            measure(
                SliverPersistentHeader::with_delegate(minimum, 60., move |_, _| header())
                    .scroll_behavior(SliverHeaderScrollBehavior::Pinned),
            )
        };
        let (group, group_frame) = measure(SliverMainAxisGroup::new([
            pinned,
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(600.))),
        ]));
        let view = CustomScrollView::new([
            group,
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(2400.))),
        ])
        .controller(scroll.clone());
        let mut tree = WidgetTree::new();
        tree.mount(view.into()).unwrap();
        let base = incular_core::time::Instant::now();
        let _ = advance_frame(&mut tree, size, base, 0);
        assert_eq!(group_frame.get().unwrap().geometry.scroll_extent, 660.);
        let mut check = |scroll_offset, relative, ms| {
            assert!(scroll.jump_to(scroll_offset));
            let display = advance_frame(&mut tree, size, base, ms);
            let header = observed.get().unwrap();
            assert_eq!(header.geometry.paint_extent, minimum);
            assert_eq!(bounds(&tree, 0, 91).unwrap().origin.y, relative);
            assert_eq!(painted_bounds(&display, ink).unwrap().origin.y, relative);
        };
        if minimum == 60. {
            check(620., -20., 16);
        } else {
            check(630., -10., 16);
            check(610., 0., 32);
        }
    }
}

#[test]
fn grouped_pinned_headers_stack_in_all_four_scroll_directions() {
    use incular_widgets::{PinnedHeaderSliver, SizedBox};
    let screen = Size::new(800., 600.);
    for axis in [Axis::Vertical, Axis::Horizontal] {
        for reverse in [false, true] {
            let scroll = ScrollController::new();
            let body = |extent| {
                if axis == Axis::Vertical {
                    SizedBox::new().height(extent)
                } else {
                    SizedBox::new().width(extent)
                }
            };
            let group = SliverMainAxisGroup::new([
                Box::new(PinnedHeaderSliver::new(body(30.))) as Box<dyn Sliver>,
                Box::new(SliverToBoxAdapter::new(body(30.))),
                Box::new(PinnedHeaderSliver::new(
                    Widget::from(body(20.)).with_key(5_u64),
                )),
                Box::new(SliverToBoxAdapter::new(body(1000.))),
            ]);
            let view = CustomScrollView::new([Box::new(group) as Box<dyn Sliver>])
                .controller(scroll.clone())
                .scroll_direction(axis)
                .reverse(reverse);
            let mut tree = WidgetTree::new();
            tree.mount(Directionality::new(TextDirection::Ltr, view).into())
                .unwrap();
            let base = incular_core::time::Instant::now();
            let _ = advance_frame(&mut tree, screen, base, 0);
            assert!(scroll.jump_to(500.));
            let _ = advance_frame(&mut tree, screen, base, 16);
            let start = if reverse {
                axis.main_extent(screen) - 50.
            } else {
                30.
            };
            assert_eq!(bounds(&tree, 0, 5).unwrap().origin, axis.offset(start, 0.));
        }
    }
}

#[test]
fn centered_groups_preserve_the_relative_offsets_on_both_sides() {
    use incular_widgets::SizedBox;
    let pair = |identity| -> Box<dyn Sliver> {
        Box::new(SliverMainAxisGroup::new([identity, identity + 1].map(
            |key| {
                Box::new(SliverToBoxAdapter::new(
                    Widget::from(SizedBox::new().height(50.)).with_key(key),
                )) as Box<dyn Sliver>
            },
        )))
    };
    let scroll = ScrollController::new();
    let view = CustomScrollView::new([pair(1_u64), pair(3_u64)])
        .center(1)
        .controller(scroll.clone());
    let mut tree = WidgetTree::new();
    tree.mount(view.into()).unwrap();
    let size = Size::new(800., 600.);
    let base = incular_core::time::Instant::now();
    let _ = advance_frame(&mut tree, size, base, 0);
    assert!(scroll.jump_to(-51.));
    let _ = advance_frame(&mut tree, size, base, 16);
    for (key, y) in [(2, 1.), (3, 51.), (4, 101.), (1, -49.)] {
        assert_eq!(bounds(&tree, 0, key).unwrap().origin, Offset::new(0., y));
    }
}

#[test]
fn adjacent_groups_do_not_displace_the_trailing_child_around_a_pinned_header() {
    use incular_widgets::{PinnedHeaderSliver, SizedBox};
    let group = |id: u64| -> Box<dyn Sliver> {
        Box::new(SliverMainAxisGroup::new([
            Box::new(PinnedHeaderSliver::new(SizedBox::new().height(20.))) as Box<dyn Sliver>,
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(20.))),
            Box::new(SliverToBoxAdapter::new(
                Widget::from(SizedBox::new().height(60.)).with_key(id),
            )),
        ]))
    };
    let scroll = ScrollController::new();
    let size = Size::new(800., 100.);
    let view = CustomScrollView::new([group(1), group(2)]).controller(scroll.clone());
    let mut tree = WidgetTree::new();
    tree.mount(view.into()).unwrap();
    let base = incular_core::time::Instant::now();
    let _ = advance_frame(&mut tree, size, base, 0);
    assert!(scroll.jump_to(70.));
    let _ = advance_frame(&mut tree, size, base, 16);
    let bottom_of_first = |tree: &WidgetTree| {
        let child = bounds(tree, 0, 1).unwrap();
        child.origin.y + child.size.height
    };
    let start = bottom_of_first(&tree);
    for (offset, time) in [(80., 32), (90., 48)] {
        assert!(scroll.jump_to(offset));
        let _ = advance_frame(&mut tree, size, base, time);
        assert_eq!(bottom_of_first(&tree), start - (offset - 70.));
    }
}

#[test]
fn nested_pinned_groups_respect_the_innermost_trailing_boundary() {
    use incular_widgets::{GlobalKey, PinnedHeaderSliver, SizedBox};
    let keys = std::array::from_fn::<_, 4, _>(|_| GlobalKey::new());
    let pinned = |index: usize| -> Box<dyn Sliver> {
        Box::new(PinnedHeaderSliver::new(
            Widget::from(SizedBox::new().height(30.)).with_key(keys[index]),
        ))
    };
    let body = |height| -> Box<dyn Sliver> {
        Box::new(SliverToBoxAdapter::new(SizedBox::new().height(height)))
    };
    let scroll = ScrollController::new();
    let view = |reverse| -> Widget {
        let nested = Box::new(SliverMainAxisGroup::new([
            pinned(2),
            body(30.),
            pinned(3),
            body(30.),
        ])) as Box<dyn Sliver>;
        let outer =
            Box::new(SliverMainAxisGroup::new([pinned(1), nested, body(30.)])) as Box<dyn Sliver>;
        CustomScrollView::new([pinned(0), outer, body(300.)])
            .controller(scroll.clone())
            .reverse(reverse)
            .into()
    };
    let size = Size::new(300., 300.);
    let base = incular_core::time::Instant::now();
    let mut tree = WidgetTree::new();
    let root = tree.mount(view(false)).unwrap();
    let mut ms = 0;
    for reverse in [false, true] {
        if reverse {
            tree.update(root, view(true)).unwrap();
        }
        let _ = advance_frame(&mut tree, size, base, ms);
        for (offset, forward) in [
            (10., [0., 30., 60., 110.]),
            (40., [0., 30., 60., 90.]),
            (70., [0., 30., 50., 80.]),
            (100., [0., 30., 20., 50.]),
        ] {
            ms += 16;
            assert!(scroll.jump_to(offset));
            let _ = advance_frame(&mut tree, size, base, ms);
            let actual = keys.map(|key| {
                let id = tree.element_with_key(&Key::Global(key)).unwrap();
                tree.element_bounds(id).unwrap().origin.y
            });
            let expected = if reverse {
                forward.map(|y| 270. - y)
            } else {
                forward
            };
            assert_eq!(actual, expected, "reverse={reverse}, offset={offset}");
        }
        ms += 16;
    }
}

#[test]
fn real_touch_reveals_floating_headers_only_inside_their_group() {
    use incular_core::{PointerDeviceKind, PointerPhase};
    use incular_gestures::PointerEvent;
    use incular_widgets::{
        SizedBox, SliverHeaderScrollBehavior as Behavior, SliverPersistentHeader,
    };
    let size = Size::new(300., 600.);
    let viewport = Rect::from_origin_size(Offset::ZERO, size);
    for (behavior, min, cases) in [
        (Behavior::Floating, 60., &[(40, 40., -20., 60.)][..]),
        (
            Behavior::Floating,
            40.,
            &[(30, 30., -10., 40.), (50, 50., 0., 50.)][..],
        ),
        (
            Behavior::FloatingPinned,
            40.,
            &[(30, 40., -10., 40.), (50, 50., 0., 50.)][..],
        ),
    ] {
        let scroll = ScrollController::new();
        let ink = Color::rgba(30, 70, 125, 255);
        let (header, trace) = measure(
            SliverPersistentHeader::with_delegate(min, 60., move |_, _| {
                Widget::box_(Size::new(300., 60.), ink).with_key(95_u64)
            })
            .scroll_behavior(behavior),
        );
        let (group, group_trace) = measure(SliverMainAxisGroup::new([
            header,
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(600.))),
        ]));
        let mut tree = WidgetTree::new();
        tree.mount(
            CustomScrollView::new([
                group,
                Box::new(SliverToBoxAdapter::new(SizedBox::new().height(2400.))),
            ])
            .controller(scroll.clone())
            .into(),
        )
        .unwrap();
        let now = incular_core::time::Instant::now();
        let _ = advance_frame(&mut tree, size, now, 0);
        assert_eq!(group_trace.get().unwrap().geometry.scroll_extent, 660.);
        assert!(scroll.jump_to(660.));
        let _ = advance_frame(&mut tree, size, now, 16);
        let send = |tree: &mut WidgetTree, phase, y, ms| {
            tree.dispatch_pointer_gesture_in_window(
                0,
                1,
                PointerDeviceKind::Touch,
                PointerEvent {
                    pointer: 1,
                    phase,
                    position: Offset::new(150., y),
                    time: now + std::time::Duration::from_millis(ms),
                },
            );
        };
        send(&mut tree, PointerPhase::Down, 300., 20);
        for (step, &(drag, paint_extent, y, height)) in cases.iter().enumerate() {
            let time = 32 + step as u64 * 16;
            send(&mut tree, PointerPhase::Move, 300. + drag as f32, time);
            let display = advance_frame(&mut tree, size, now, time);
            assert_eq!(scroll.offset(), 660. - drag as f32);
            assert_eq!(
                trace.get().unwrap().geometry.paint_extent,
                paint_extent,
                "{behavior:?}"
            );
            let expected = Rect::from_origin_size(Offset::new(0., y), Size::new(300., height));
            assert_eq!(bounds(&tree, 0, 95), Some(expected));
            assert_eq!(painted_bounds(&display, ink), Some(expected));
            assert_eq!(
                expected.intersection(viewport).unwrap().size.height,
                drag as f32
            );
        }
    }
}

#[test]
fn show_on_screen_reserves_the_pinned_header_space_inside_a_group() {
    use incular_widgets::{PinnedHeaderSliver, Scrollable, ShowOnScreen, SizedBox};
    let scroll = ScrollController::new();
    let group = SliverMainAxisGroup::new([
        Box::new(PinnedHeaderSliver::new(SizedBox::new().height(50.))) as Box<dyn Sliver>,
        Box::new(SliverToBoxAdapter::new(
            Widget::from(SizedBox::new().height(50.)).with_key(1_u64),
        )),
        Box::new(SliverToBoxAdapter::new(SizedBox::new().height(400.))),
    ]);
    let size = Size::new(300., 100.);
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomScrollView::new([Box::new(group) as Box<dyn Sliver>])
            .controller(scroll.clone())
            .into(),
    )
    .unwrap();
    let now = incular_core::time::Instant::now();
    let _ = advance_frame(&mut tree, size, now, 0);
    assert!(scroll.jump_to(200.));
    let _ = advance_frame(&mut tree, size, now, 16);
    let tile = tree.element_with_key(&Key::Value(1)).unwrap();
    assert_eq!(
        Scrollable::show_on_screen(&tree, tile, ShowOnScreen::default()),
        1
    );
    let _ = advance_frame(&mut tree, size, now, 32);
    assert_eq!(bounds(&tree, 0, 1).unwrap().origin, Offset::new(0., 50.));
}

#[test]
fn grouped_ensure_visible_aligns_a_cached_target_to_the_leading_edge() {
    use incular_widgets::{EnsureVisible, Scrollable, SizedBox};
    let scroll = ScrollController::new();
    let group = SliverMainAxisGroup::new([
        Box::new(SliverToBoxAdapter::new(SizedBox::new().height(300.))) as Box<dyn Sliver>,
        Box::new(SliverToBoxAdapter::new(
            Widget::from(SizedBox::new().height(100.)).with_key(1_u64),
        )),
        Box::new(SliverToBoxAdapter::new(SizedBox::new().height(300.))),
    ]);
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomScrollView::new([Box::new(group) as Box<dyn Sliver>])
            .controller(scroll.clone())
            .into(),
    )
    .unwrap();
    let size = Size::new(300., 300.);
    let now = incular_core::time::Instant::now();
    let _ = advance_frame(&mut tree, size, now, 0);
    let target = tree.element_with_key(&Key::Value(1)).unwrap();
    assert_eq!(
        Scrollable::ensure_visible(&tree, target, EnsureVisible::new()),
        1
    );
    let _ = advance_frame(&mut tree, size, now, 16);
    assert_eq!(scroll.offset(), 300.);
    assert_eq!(bounds(&tree, 0, 1).unwrap().origin, Offset::ZERO);
}

#[test]
fn reversed_group_maps_its_child_origin_to_global_coordinates() {
    let group =
        SliverMainAxisGroup::new([70., 20., 700.].into_iter().enumerate().map(|(i, height)| {
            Box::new(SliverToBoxAdapter::new(
                Widget::box_(Size::new(300., height), Color::BLACK).with_key(i as u64),
            )) as Box<dyn Sliver>
        }));
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomScrollView::new([Box::new(group) as Box<dyn Sliver>])
            .reverse(true)
            .into(),
    )
    .unwrap();
    let _ = advance_frame(
        &mut tree,
        Size::new(300., 400.),
        incular_core::time::Instant::now(),
        0,
    );
    let target = tree.element_with_key(&Key::Value(1)).unwrap();
    let expected = Offset::new(0., 310.);
    assert_eq!(
        tree.element_local_to_global(target, Offset::ZERO, None),
        Ok(expected)
    );
    assert_eq!(bounds(&tree, 0, 1).unwrap().origin, expected);
}

#[test]
fn grouped_tap_down_reports_exact_local_and_global_positions() {
    use incular_core::PointerPhase;
    use incular_gestures::PointerEvent;
    use incular_widgets::{GestureDetector, HitTestBehavior, PointerDeviceKind, SizedBox};
    use std::{cell::RefCell, time::Duration};

    let scenarios = [
        (false, 0., [(0, 5.), (0, 15.), (1, 5.)]),
        (false, 10., [(0, 15.), (1, 5.), (1, 15.)]),
        (true, 0., [(1, 15.), (0, 5.), (0, 15.)]),
        (true, 10., [(1, 5.), (1, 15.), (0, 5.)]),
    ];
    for reverse in [false, true] {
        let received = Rc::new(RefCell::new(Vec::new()));
        let group = SliverMainAxisGroup::new((0..2).map(|index| {
            let received = received.clone();
            let target = GestureDetector::new(SizedBox::new().height(20.))
                .behavior(HitTestBehavior::Opaque)
                .on_tap_down(move |d| {
                    received
                        .borrow_mut()
                        .push((index, d.local_position, d.global_position));
                });
            Box::new(SliverToBoxAdapter::new(target)) as Box<dyn Sliver>
        }));
        let scroll = ScrollController::new();
        let mut tree = WidgetTree::new();
        tree.mount(
            CustomScrollView::new([Box::new(group) as Box<dyn Sliver>])
                .controller(scroll.clone())
                .reverse(reverse)
                .into(),
        )
        .unwrap();
        let now = incular_core::time::Instant::now();
        let size = Size::new(30., 30.);
        for (_, offset, expected) in scenarios.into_iter().filter(|(r, _, _)| *r == reverse) {
            if offset > 0. {
                assert!(scroll.jump_to(offset));
            }
            let base = now + Duration::from_millis(offset as u64 * 100);
            let _ = advance_frame(&mut tree, size, base, 0);
            for (i, ((index, local_y), y)) in expected.into_iter().zip([5., 15., 25.]).enumerate() {
                let position = Offset::new(15., y);
                for (phase, ms) in [(PointerPhase::Down, 0), (PointerPhase::Up, 20)] {
                    tree.dispatch_pointer_gesture_in_window(
                        0,
                        1,
                        PointerDeviceKind::Touch,
                        PointerEvent {
                            pointer: 1,
                            position,
                            phase,
                            time: base + Duration::from_millis(i as u64 * 150 + 50 + ms),
                        },
                    );
                }
                assert_eq!(
                    received.borrow_mut().drain(..).collect::<Vec<_>>(),
                    vec![(index, Offset::new(15., local_y), position)],
                    "reverse={reverse}, offset={offset}, y={y}",
                );
            }
        }
    }
}

#[test]
fn a_tap_to_reveal_the_first_row_of_a_nested_group_does_not_scroll() {
    use incular_core::PointerPhase;
    use incular_gestures::PointerEvent;
    use incular_widgets::{EnsureVisible, GestureDetector, HitTestBehavior, Scrollable, SizedBox};

    let scroll = ScrollController::new();
    let clicked = Rc::new(Cell::new(None));
    let group = SliverMainAxisGroup::new((1..=3).map(|group| {
        let clicked = clicked.clone();
        let list = SliverList::builder(60, move |index| {
            let clicked = clicked.clone();
            let row = GestureDetector::new(SizedBox::new().height(72.))
                .behavior(HitTestBehavior::Opaque)
                .on_tap(move || clicked.set(Some((group, index))));
            Widget::from(row).with_key(group as u64 * 100 + index as u64)
        });
        Box::new(SliverMainAxisGroup::new(
            [Box::new(list) as Box<dyn Sliver>],
        )) as Box<dyn Sliver>
    }));
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomScrollView::new([Box::new(group) as Box<dyn Sliver>])
            .controller(scroll.clone())
            .into(),
    )
    .unwrap();
    let now = incular_core::time::Instant::now();
    let size = Size::new(800., 600.);
    let _ = advance_frame(&mut tree, size, now, 0);
    assert!(scroll.jump_to(4320.));
    let _ = advance_frame(&mut tree, size, now, 16);
    let row = tree.element_with_key(&Key::Value(200)).unwrap();
    assert_eq!(tree.element_bounds(row).unwrap().origin, Offset::ZERO);
    for (phase, ms) in [(PointerPhase::Down, 30), (PointerPhase::Up, 50)] {
        tree.dispatch_gesture(PointerEvent {
            pointer: 1,
            position: Offset::new(400., 36.),
            phase,
            time: now + std::time::Duration::from_millis(ms),
        });
    }
    assert_eq!(clicked.get(), Some((2, 0)));
    assert_eq!(
        Scrollable::ensure_visible(&tree, row, EnsureVisible::new()),
        0
    );
    let _ = advance_frame(&mut tree, size, now, 64);
    assert_eq!(scroll.offset(), 4320.);
}

#[test]
fn reversed_group_hits_only_the_gesture_region_near_the_trailing_edge() {
    use incular_core::PointerPhase;
    use incular_gestures::PointerEvent;
    use incular_widgets::{GestureDetector, HitTestBehavior, SizedBox};
    let taps = Rc::new(Cell::new(0));
    let tally = taps.clone();
    let child = GestureDetector::new(SizedBox::new().height(50.))
        .behavior(HitTestBehavior::Opaque)
        .on_tap(move || tally.set(tally.get() + 1));
    let group = SliverMainAxisGroup::new([
        Box::new(SliverToBoxAdapter::new(child)) as Box<dyn Sliver>,
        Box::new(SliverToBoxAdapter::new(SizedBox::new().height(20.))),
    ]);
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomScrollView::new([Box::new(group) as Box<dyn Sliver>])
            .reverse(true)
            .into(),
    )
    .unwrap();
    let now = incular_core::time::Instant::now();
    let _ = advance_frame(&mut tree, Size::new(300., 70.), now, 0);
    for (y, start, expected) in [(10., 10, 0), (69., 200, 1)] {
        for (phase, ms) in [(PointerPhase::Down, 0), (PointerPhase::Up, 20)] {
            tree.dispatch_gesture(PointerEvent {
                pointer: 1,
                position: Offset::new(0., y),
                phase,
                time: now + std::time::Duration::from_millis(start + ms),
            });
        }
        assert_eq!(taps.get(), expected, "tap at x=0, y={y}");
    }
}

#[test]
fn grouped_cached_child_stays_mounted_and_semantic_but_does_not_paint() {
    use incular_widgets::Semantics;
    let ink = Color::rgba(30, 91, 132, 255);
    let group = SliverMainAxisGroup::new([
        Box::new(SliverToBoxAdapter::new(
            Semantics::new(Widget::box_(Size::new(300., 300.), Color::BLACK))
                .container(true)
                .label("a"),
        )) as Box<dyn Sliver>,
        Box::new(SliverToBoxAdapter::new(
            Widget::from(
                Semantics::new(Widget::box_(Size::new(300., 100.), ink))
                    .container(true)
                    .label("b"),
            )
            .with_key(1_u64),
        )),
    ]);
    let mut tree = WidgetTree::new();
    tree.mount(CustomScrollView::new([Box::new(group) as Box<dyn Sliver>]).into())
        .unwrap();
    let display = advance_frame(
        &mut tree,
        Size::new(300., 300.),
        incular_core::time::Instant::now(),
        0,
    );
    assert!(tree.element_with_key(&Key::Value(1)).is_some());
    assert_eq!(painted_bounds(&display, ink), None);
    tree.update_semantics();
    assert_eq!(
        tree.semantics()
            .iter()
            .filter(|(_, n)| n.label.as_deref() == Some("b"))
            .count(),
        1
    );
}

#[test]
fn grouped_ensure_semantics_retains_an_uncached_adapter_without_painting_it() {
    use incular_widgets::{Semantics, SizedBox, SliverEnsureSemantics};
    let ink = Color::rgba(30, 91, 132, 255);
    let adapter = |label, color| {
        SliverToBoxAdapter::new(
            Semantics::new(Widget::box_(Size::new(800., 18.), color))
                .container(true)
                .label(label),
        )
    };
    for keep in [false, true] {
        let tail: Box<dyn Sliver> = if keep {
            Box::new(SliverEnsureSemantics::new(adapter("b", ink)))
        } else {
            Box::new(adapter("b", ink))
        };
        let group = SliverMainAxisGroup::new([
            Box::new(SliverEnsureSemantics::new(adapter("a", Color::BLACK))) as Box<dyn Sliver>,
            Box::new(SliverList::builder(50, |_| SizedBox::new().height(30.))),
            tail,
        ]);
        let mut tree = WidgetTree::new();
        tree.mount(CustomScrollView::new([Box::new(group) as Box<dyn Sliver>]).into())
            .unwrap();
        let display = advance_frame(
            &mut tree,
            Size::new(800., 600.),
            incular_core::time::Instant::now(),
            0,
        );
        assert_eq!(painted_bounds(&display, ink), None);
        tree.update_semantics();
        assert_eq!(
            tree.semantics()
                .iter()
                .filter(|(_, n)| n.label.as_deref() == Some("a"))
                .count(),
            1
        );
        assert_eq!(
            tree.semantics()
                .iter()
                .filter(|(_, n)| n.label.as_deref() == Some("b"))
                .count(),
            usize::from(keep),
            "ensure={keep}"
        );
    }
}

#[test]
fn grouped_pin_geometry_remains_finite_at_a_fractional_scroll_boundary() {
    use incular_widgets::{PinnedHeaderSliver, SizedBox};

    let mut slivers: Vec<Box<dyn Sliver>> = Vec::new();
    let mut traces = Vec::new();
    for _ in 0..3 {
        slivers.push(Box::new(SliverToBoxAdapter::new(
            SizedBox::new().height(70.),
        )));
        let (header, measured) = measure(PinnedHeaderSliver::new(SizedBox::new().height(70.)));
        slivers.push(header);
        traces.push(measured);
    }
    let scroll = ScrollController::new();
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomScrollView::new([Box::new(SliverMainAxisGroup::new(slivers)) as Box<dyn Sliver>])
            .controller(scroll.clone())
            .into(),
    )
    .unwrap();
    let now = incular_core::time::Instant::now();
    let size = Size::new(800., 201.);
    let _ = advance_frame(&mut tree, size, now, 0);
    let requested = 60.226_784_280_852_97_f64 as f32;
    assert!(scroll.jump_to(requested));
    let _ = advance_frame(&mut tree, size, now, 16);
    assert_eq!(scroll.offset(), requested);
    for trace in traces {
        let frame = trace.get().unwrap();
        assert!(frame.geometry.paint_extent.is_finite());
        assert!(frame.geometry.layout_extent >= 0.);
        assert!(frame.geometry.layout_extent <= frame.geometry.paint_extent);
        assert!(frame.geometry.paint_extent <= frame.constraints.remaining_paint_extent + 0.000_01);
    }
}

#[test]
fn a_non_floating_grouped_header_stays_offscreen_when_scrolling_back_partway() {
    use incular_widgets::{SizedBox, SliverPersistentHeader};
    let ink = Color::rgba(30, 70, 125, 255);
    let scroll = ScrollController::new();
    let (header, trace) = measure(SliverPersistentHeader::with_delegate(
        30.,
        60.,
        move |_, _| Widget::box_(Size::new(300., 60.), ink),
    ));
    let (group, group_trace) = measure(SliverMainAxisGroup::new([
        header,
        Box::new(SliverToBoxAdapter::new(SizedBox::new().height(600.))),
    ]));
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomScrollView::new([
            group,
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(2400.))),
        ])
        .controller(scroll.clone())
        .into(),
    )
    .unwrap();
    let now = incular_core::time::Instant::now();
    let size = Size::new(300., 600.);
    let _ = advance_frame(&mut tree, size, now, 0);
    assert_eq!(group_trace.get().unwrap().geometry.scroll_extent, 660.);
    assert!(scroll.jump_to(660.));
    let _ = advance_frame(&mut tree, size, now, 16);
    assert!(scroll.jump_to(630.));
    let display = advance_frame(&mut tree, size, now, 32);
    let header = trace.get().unwrap();
    assert_eq!(header.constraints.scroll_offset, 630.);
    assert_eq!(header.geometry.layout_extent, 0.);
    assert_eq!(painted_bounds(&display, ink), None);
}

#[test]
fn grouped_snap_paints_only_the_remaining_group_after_touch_release() {
    use incular_core::{PointerDeviceKind, PointerPhase};
    use incular_gestures::PointerEvent;
    use incular_widgets::{
        SizedBox, SliverHeaderScrollBehavior as Behavior, SliverPersistentHeader,
    };
    let size = Size::new(300., 600.);
    let viewport = Rect::from_origin_size(Offset::ZERO, size);
    let ink = Color::rgba(30, 70, 125, 255);

    for (behavior, extent_before) in [(Behavior::Floating, 10.), (Behavior::FloatingPinned, 30.)] {
        let scroll = ScrollController::new();
        let (header, trace) = measure(
            SliverPersistentHeader::with_delegate(30., 60., move |_, _| {
                Widget::box_(Size::new(300., 60.), ink).with_key(95_u64)
            })
            .scroll_behavior(behavior)
            .snap(true),
        );
        let (group, group_trace) = measure(SliverMainAxisGroup::new([
            header,
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(600.))),
        ]));
        let mut tree = WidgetTree::new();
        tree.mount(
            CustomScrollView::new([
                group,
                Box::new(SliverToBoxAdapter::new(SizedBox::new().height(2400.))),
            ])
            .controller(scroll.clone())
            .into(),
        )
        .unwrap();
        let now = incular_core::time::Instant::now();
        let _ = advance_frame(&mut tree, size, now, 0);
        assert_eq!(group_trace.get().unwrap().geometry.scroll_extent, 660.);
        assert!(scroll.jump_to(660.));
        let _ = advance_frame(&mut tree, size, now, 16);
        let send = |tree: &mut WidgetTree, phase, y, ms| {
            tree.dispatch_pointer_gesture_in_window(
                0,
                1,
                PointerDeviceKind::Touch,
                PointerEvent {
                    pointer: 1,
                    position: Offset::new(150., y),
                    phase,
                    time: now + std::time::Duration::from_millis(ms),
                },
            );
        };
        send(&mut tree, PointerPhase::Down, 300., 20);
        send(&mut tree, PointerPhase::Move, 310., 32);
        let dragging = advance_frame(&mut tree, size, now, 32);
        assert_eq!(scroll.offset(), 650.);
        assert_eq!(
            trace.get().unwrap().geometry.paint_extent,
            extent_before,
            "{behavior:?}"
        );
        let before = Rect::from_origin_size(Offset::new(0., -20.), Size::new(300., 30.));
        assert_eq!(painted_bounds(&dragging, ink), Some(before), "{behavior:?}");
        let held = advance_frame(&mut tree, size, now, 100);
        assert_eq!(painted_bounds(&held, ink), Some(before), "{behavior:?}");

        send(&mut tree, PointerPhase::Up, 310., 200);
        let _ = advance_frame(&mut tree, size, now, 200);
        for ms in [216, 248, 320, 400] {
            let _ = advance_frame(&mut tree, size, now, ms);
        }
        let settled = advance_frame(&mut tree, size, now, 533);
        let after = Rect::from_origin_size(Offset::new(0., -50.), Size::new(300., 60.));
        assert_eq!(scroll.offset(), 650., "{behavior:?}");
        assert_eq!(
            trace.get().unwrap().geometry.paint_extent,
            60.,
            "{behavior:?}"
        );
        assert_eq!(painted_bounds(&settled, ink), Some(after), "{behavior:?}");
        assert_eq!(after.intersection(viewport).unwrap().size.height, 10.);
    }
}

#[test]
fn grouped_sliver_list_recovers_when_zero_height_rows_gain_content() {
    use incular_core::{PointerDeviceKind, PointerPhase};
    use incular_gestures::PointerEvent;
    use incular_widgets::SizedBox;

    let scroll = ScrollController::new();
    let size = Size::new(800., 600.);
    let view = Rect::from_origin_size(Offset::ZERO, size);
    let color = |i: usize| Color::rgba(i as u8 + 1, 70, 125, 255);
    let build = |skip: bool| {
        let list = SliverList::builder(30, move |index| {
            if skip && index % 2 == 1 {
                return Widget::from(SizedBox::shrink());
            }
            // Flutter's test font is Ahem (80px); the two nested paddings
            // contribute 4px at each vertical edge each, giving a 96px row.
            Widget::box_(Size::new(800., 96.), color(index))
        });
        let group = SliverMainAxisGroup::new([Box::new(list) as Box<dyn Sliver>]);
        CustomScrollView::new([Box::new(group) as Box<dyn Sliver>])
            .controller(scroll.clone())
            .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(build(true)).unwrap();
    let now = incular_core::time::Instant::now();
    let visible = |display: &DisplayList| {
        (0..30)
            .filter(|&i| {
                painted_bounds(display, color(i))
                    .and_then(|r| r.intersection(view))
                    .is_some()
            })
            .collect::<Vec<_>>()
    };
    let send = |tree: &mut WidgetTree, phase, y, ms| {
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: 1,
                position: Offset::new(400., y),
                phase,
                time: now + std::time::Duration::from_millis(ms),
            },
        );
    };
    let drag = |tree: &mut WidgetTree, dy: f32, ms| {
        send(tree, PointerPhase::Down, 300., ms);
        send(tree, PointerPhase::Move, 300. + dy, ms + 16);
        let _ = advance_frame(tree, size, now, ms + 16);
        send(tree, PointerPhase::Up, 300. + dy, ms + 128);
        advance_frame(tree, size, now, ms + 144)
    };
    let initial = advance_frame(&mut tree, size, now, 0);
    assert_eq!(visible(&initial), (0..=12).step_by(2).collect::<Vec<_>>());
    let moved = drag(&mut tree, -750., 20);
    assert_eq!(scroll.offset(), 750.);
    assert_eq!(scroll.max_offset(), 840.);
    let items = visible(&moved);
    assert!(
        items.contains(&16) && items.contains(&28) && !items.contains(&15),
        "offset={}, rows={items:?}",
        scroll.offset()
    );
    tree.update(root, build(false)).unwrap();
    let rebuilt = advance_frame(&mut tree, size, now, 180);
    assert_eq!(scroll.offset(), 750.);
    assert_eq!(scroll.max_offset(), 1800.);
    assert_eq!(
        visible(&rebuilt),
        (12..=19).collect::<Vec<_>>(),
        "offset={}",
        scroll.offset()
    );
    let moved = drag(&mut tree, 250., 200);
    assert_eq!(scroll.offset(), 500.);
    assert_eq!(scroll.max_offset(), 1800.);
    assert_eq!(
        visible(&moved),
        (10..=16).collect::<Vec<_>>(),
        "offset={}",
        scroll.offset()
    );
    let moved = drag(&mut tree, 250., 360);
    assert_eq!(scroll.offset(), 346.);
    assert_eq!(scroll.max_offset(), 1896.);
    assert_eq!(
        visible(&moved),
        (7..=13).collect::<Vec<_>>(),
        "offset={}",
        scroll.offset()
    );
    for ms in [520, 680, 840] {
        let _ = drag(&mut tree, 250., ms);
    }
    let settled = advance_frame(&mut tree, size, now, 1_000);
    assert_eq!(scroll.offset(), 0.);
    assert_eq!(scroll.max_offset(), 2280.);
    assert_eq!(
        visible(&settled),
        (0..=6).collect::<Vec<_>>(),
        "offset={}",
        scroll.offset()
    );
}
