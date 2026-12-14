//! Output-sensitive invalidation: count actual layout work as well as cached visits.
use incular_config::{Alignment, Constraints};
use incular_core::Offset;
use incular_core::{Color, Size};
use incular_text::TextBaseline;
use incular_widgets::internal::{Key, WidgetTree};
use incular_widgets::{Align, Column, Directionality, TextDirection, Widget};
use incular_widgets::{
    LeafRenderObjectWidget, MultiChildRenderObjectWidget, RenderBox, RenderBoxChildren,
    RenderBoxDryChildren, RenderBoxLayout, RenderObjectWidget, SingleChildRenderObjectWidget,
};
use std::{cell::Cell, rc::Rc};

fn leaf(w: f32, h: f32) -> Widget {
    Widget::box_(Size::new(w, h), Color::BLACK).with_key(9_u64)
}
fn bounds() -> Constraints {
    Constraints::tight(Size::new(400., 300.))
}

#[test]
fn changing_only_the_unread_axis_in_a_thousand_rows() {
    let mut tree = WidgetTree::new();
    let scene = Directionality::new(
        TextDirection::Ltr,
        Column::new((0..1000).map(|i| {
            Align::new(
                Alignment::TOP_LEFT,
                if i == 0 {
                    leaf(10., 20.)
                } else {
                    Widget::box_(Size::new(10., 20.), Color::WHITE)
                },
            )
        })),
    );
    tree.mount(scene.into()).unwrap();
    tree.layout(bounds()).unwrap();
    let child = tree.element_with_key(&Key::from(9_u64)).unwrap();
    for (w, h) in [(30., 20.), (30., 35.), (80., 35.)] {
        let prev = tree.diagnostics();
        tree.update(child, leaf(w, h)).unwrap();
        tree.layout(bounds()).unwrap();
        let now = tree.diagnostics();
        let delta = (
            now.layouts - prev.layouts,
            now.layout_cache_hits - prev.layout_cache_hits,
        );
        eprintln!("{w}x{h}: {delta:?}");
        if h == 20. || w == 80. {
            assert_eq!(delta.0, 1);
            assert!(delta.1 <= 3);
        } else {
            assert_eq!(delta.0, 3);
        }
        assert_eq!(tree.element_bounds(child).unwrap().size, Size::new(w, h));
    }
}

#[derive(Clone, Copy)]
enum Read {
    Neither,
    Width,
    Height,
    Legacy,
    Alpha,
    Ideo,
    Intrinsic,
    BaselineWidth,
    Adaptive,
}
#[derive(Clone)]
struct Reader(Read, Rc<Cell<usize>>);
impl RenderObjectWidget for Reader {
    type RenderObject = Self;
    fn create_render_object(&self) -> Self {
        self.clone()
    }
}
impl RenderBox for Reader {
    fn perform_layout(&mut self, c: Constraints, kids: &mut RenderBoxChildren<'_>) -> Size {
        self.1.set(self.1.get() + 1);
        for i in 0..kids.len() {
            let x = if matches!(self.0, Read::Legacy) {
                kids.layout_child(i, c.loosen()).width
            } else {
                kids.layout_child_only(i, c.loosen()).unwrap();
                match self.0 {
                    Read::Adaptive if c.max_width() < 350. => kids.child_height(i).unwrap(),
                    Read::Width | Read::Adaptive => kids.child_width(i).unwrap(),
                    Read::Height => kids.child_height(i).unwrap(),
                    Read::Alpha => kids
                        .child_baseline(i, TextBaseline::Alphabetic)
                        .unwrap_or(0.),
                    Read::Intrinsic => kids.dry(|dry| dry.max_intrinsic_width(i, 100.)).unwrap(),
                    _ => 0.,
                }
            };
            kids.position_child(i, Offset::new(x, i as f32 * 10.));
        }
        c.biggest()
    }
    fn compute_distance_to_actual_baseline(
        &self,
        _: TextBaseline,
        layout: &RenderBoxLayout<'_>,
    ) -> Option<f32> {
        match self.0 {
            Read::Ideo => layout.child_baseline(0, TextBaseline::Ideographic),
            Read::BaselineWidth => layout.child_width(0),
            _ => None,
        }
    }
}
fn reader(read: Read, child: Widget, calls: &Rc<Cell<usize>>) -> Widget {
    SingleChildRenderObjectWidget::new(Reader(read, calls.clone()), Some(child)).into()
}

#[test]
fn custom_layout_tracks_reads_not_just_tightness() {
    for (mode, expected) in [
        (Read::Neither, [1, 1]),
        (Read::Width, [2, 2]),
        (Read::Height, [1, 2]),
        (Read::Legacy, [2, 3]),
        (Read::BaselineWidth, [2, 2]),
    ] {
        let mut tree = WidgetTree::new();
        let calls = Rc::new(Cell::new(0));
        let root = tree.mount(reader(mode, leaf(10., 20.), &calls)).unwrap();
        tree.layout(bounds()).unwrap();
        let child = tree.element_with_key(&Key::from(9_u64)).unwrap();
        let w = f32::from_bits(10_f32.to_bits() + 1);
        for (h, count) in [(20., expected[0]), (21., expected[1])] {
            tree.update(child, leaf(w, h)).unwrap();
            tree.layout(bounds()).unwrap();
            assert_eq!(calls.get(), count);
            let rect = tree.element_bounds(child).unwrap();
            assert_eq!(rect.size, Size::new(w, h));
            let x = match mode {
                Read::Width | Read::Legacy => w,
                Read::Height => h,
                _ => 0.,
            };
            assert_eq!(rect.origin.x.to_bits(), x.to_bits());
            if matches!(mode, Read::BaselineWidth) {
                assert_eq!(
                    tree.baseline_for(tree.render_id(root).unwrap(), TextBaseline::Alphabetic),
                    Some(w)
                );
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Metrics(f32, f32, f32);
impl RenderObjectWidget for Metrics {
    type RenderObject = Self;
    fn create_render_object(&self) -> Self {
        *self
    }
    fn update_render_object(&self, r: &mut Self) -> incular_widgets::RenderObjectUpdate {
        *r = *self;
        incular_widgets::RenderObjectUpdate::Layout
    }
}
impl RenderBox for Metrics {
    fn perform_layout(&mut self, c: Constraints, _: &mut RenderBoxChildren<'_>) -> Size {
        if self.0 < 0. {
            return Size::new(401., 0.);
        }
        c.constrain(Size::new(40., 30.))
    }
    fn compute_distance_to_actual_baseline(
        &self,
        b: TextBaseline,
        _: &RenderBoxLayout<'_>,
    ) -> Option<f32> {
        Some(if b == TextBaseline::Alphabetic {
            self.0
        } else {
            self.1
        })
    }
    fn compute_max_intrinsic_width(&self, _: f32, _: &RenderBoxDryChildren<'_>) -> f32 {
        self.2
    }
}
fn metric(a: f32, i: f32, w: f32) -> Widget {
    Widget::from(LeafRenderObjectWidget::new(Metrics(a, i, w))).with_key(9_u64)
}

#[test]
fn actual_baselines_are_independent_and_dry_reads_survive_equal_geometry() {
    for (mode, counts) in [
        (Read::Alpha, [1, 2, 2]),
        (Read::Ideo, [2, 2, 2]),
        (Read::Intrinsic, [2, 3, 4]),
    ] {
        let mut tree = WidgetTree::new();
        let calls = Rc::new(Cell::new(0));
        let root = tree
            .mount(reader(mode, metric(2., 4., 8.), &calls))
            .unwrap();
        tree.layout(bounds()).unwrap();
        let child = tree.element_with_key(&Key::from(9_u64)).unwrap();
        for ((a, i, w), expected) in [(2., 5., 8.), (3., 5., 8.), (3., 5., 9.)]
            .into_iter()
            .zip(counts)
        {
            tree.update(child, metric(a, i, w)).unwrap();
            tree.layout(bounds()).unwrap();
            assert_eq!(calls.get(), expected);
            match mode {
                Read::Alpha => assert_eq!(tree.element_bounds(child).unwrap().origin.x, a),
                Read::Ideo => assert_eq!(
                    tree.baseline_for(tree.render_id(root).unwrap(), TextBaseline::Alphabetic),
                    Some(i)
                ),
                _ => assert_eq!(tree.element_bounds(child).unwrap().origin.x, w),
            }
        }
    }
}
#[test]
fn failed_validation_does_not_swallow_retry_or_replace_parent_constraints() {
    let mut tree = WidgetTree::new();
    let calls = Rc::new(Cell::new(0));
    let root = tree
        .mount(reader(Read::Alpha, metric(2., 4., 8.), &calls))
        .unwrap();
    tree.layout(bounds()).unwrap();
    let child = tree.element_with_key(&Key::from(9_u64)).unwrap();
    tree.update(child, metric(-1., 4., 8.)).unwrap();
    assert!(tree.layout(bounds()).is_err());
    tree.update(child, metric(3., 4., 8.)).unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(tree.element_bounds(child).unwrap().origin.x, 3.);
    tree.update(child, metric(3., 5., 8.)).unwrap();
    tree.layout(Constraints::tight(Size::new(20., 20.)))
        .unwrap();
    assert_eq!(tree.element_bounds(root).unwrap().size, Size::new(20., 20.));
    assert_eq!(
        tree.element_bounds(child).unwrap().size,
        Size::new(20., 20.)
    );
}
#[test]
fn repeated_nested_marks_collapse_and_direct_requests_win_in_either_order() {
    let mut tree = WidgetTree::new();
    let calls = Rc::new(Cell::new(0));
    let mut widget = leaf(10., 20.);
    for _ in 0..32 {
        widget = reader(Read::Width, widget, &calls);
    }
    let root = tree.mount(widget).unwrap();
    tree.layout(bounds()).unwrap();
    let child = tree.element_with_key(&Key::from(9_u64)).unwrap();
    let id = tree.render_id(child).unwrap();
    for _ in 0..100 {
        assert!(tree.mark_needs_layout(id));
    }
    let before = tree.diagnostics();
    tree.layout(bounds()).unwrap();
    assert_eq!(tree.diagnostics().layouts - before.layouts, 1);
    assert_eq!(calls.get(), 32);
    tree.update(child, leaf(30., 20.)).unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(calls.get(), 33);
    assert_eq!(
        tree.element_bounds(child).unwrap().origin.x,
        31. * 400. + 30.
    );
    let parent = tree.render_id(root).unwrap();
    for (n, order) in [[id, parent], [parent, id]].into_iter().enumerate() {
        for render in order {
            assert!(tree.mark_needs_layout(render));
        }
        tree.layout(bounds()).unwrap();
        assert_eq!(calls.get(), 34 + n);
    }
}

#[test]
fn keyed_order_change_supersedes_pending_child_reads() {
    let scene = |reverse: bool, calls: &Rc<Cell<usize>>| {
        let mut children = [
            leaf(10., 20.),
            Widget::box_(Size::new(20., 20.), Color::WHITE).with_key(10_u64),
        ];
        if reverse {
            children.reverse();
        }
        Widget::from(MultiChildRenderObjectWidget::new(
            Reader(Read::Neither, calls.clone()),
            children,
        ))
    };
    let mut tree = WidgetTree::new();
    let calls = Rc::new(Cell::new(0));
    let root = tree.mount(scene(false, &calls)).unwrap();
    tree.layout(bounds()).unwrap();
    let id = tree.element_with_key(&Key::from(9_u64)).unwrap();
    tree.update(id, leaf(25., 20.)).unwrap();
    tree.update(root, scene(true, &calls)).unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(tree.element_bounds(id).unwrap().origin.y, 10.);
    assert_eq!(calls.get(), 2);
}

#[test]
fn child_callback_updates_parent_placement_and_focus_in_the_same_pass() {
    use incular_widgets::{Focus, FocusNode, SizeChangedLayoutNotifier};
    #[derive(Clone)]
    struct Observer(Rc<Cell<Size>>);
    impl RenderObjectWidget for Observer {
        type RenderObject = Self;
        fn create_render_object(&self) -> Self {
            self.clone()
        }
    }
    impl RenderBox for Observer {
        fn perform_layout(&mut self, c: Constraints, kids: &mut RenderBoxChildren<'_>) -> Size {
            kids.layout_child_only(0, c.loosen()).unwrap();
            // Not a child_size read. The notification updates a side channel.
            kids.position_child(0, Offset::new(self.0.get().width, 0.));
            c.biggest()
        }
    }
    let events = Rc::new(Cell::new(Size::ZERO));
    let focus = FocusNode::new();
    let child = SizeChangedLayoutNotifier::new(
        {
            let events = events.clone();
            move |size| events.set(size)
        },
        Focus::new(leaf(20., 20.)).node(focus.clone()),
    );
    let mut tree = WidgetTree::new();
    tree.enable_hosted_focus();
    tree.mount(
        SingleChildRenderObjectWidget::new(Observer(events.clone()), Some(child.into())).into(),
    )
    .unwrap();
    tree.layout(bounds()).unwrap();
    let id = tree.element_with_key(&Key::from(9_u64)).unwrap();
    tree.update(id, leaf(70., 20.)).unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(events.get(), Size::new(70., 20.));
    assert_eq!(tree.element_bounds(id).unwrap().origin.x, 70.);
    assert_eq!(focus.offset().x, 70.);
    assert_eq!(focus.size().width, events.get().width);
    assert_eq!(focus.size().height, events.get().height);
}

#[test]
fn several_dirty_wrap_children_are_checked_without_relaying_out_clean_siblings() {
    use incular_widgets::Wrap;
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            Wrap::new(
                (0_u64..200).map(|i| Widget::box_(Size::new(10., 10.), Color::BLACK).with_key(i)),
            ),
        )
        .into(),
    )
    .unwrap();
    tree.layout(bounds()).unwrap();
    for key in [0_u64, 25, 99, 199] {
        let child = tree.element_with_key(&Key::from(key)).unwrap();
        tree.mark_needs_layout(tree.render_id(child).unwrap());
    }
    let before = tree.diagnostics();
    tree.layout(bounds()).unwrap();
    assert_eq!(tree.diagnostics().layouts - before.layouts, 4);
    assert!(tree.diagnostics().layout_cache_hits - before.layout_cache_hits <= 2);
}

#[test]
fn reads_are_replaced_not_accumulated_on_constraint_change() {
    let calls = Rc::new(Cell::new(0));
    let mut tree = WidgetTree::new();
    tree.mount(reader(Read::Adaptive, leaf(10., 20.), &calls))
        .unwrap();
    tree.layout(bounds()).unwrap();
    let child = tree.element_with_key(&Key::from(9_u64)).unwrap();
    assert_eq!(tree.element_bounds(child).unwrap().origin.x, 10.);
    let smaller = Constraints::tight(Size::new(340., 300.));
    tree.layout(smaller).unwrap();
    assert_eq!(tree.element_bounds(child).unwrap().origin.x, 20.);
    tree.update(child, leaf(40., 20.)).unwrap();
    tree.layout(smaller).unwrap();
    assert_eq!(calls.get(), 2);
    tree.update(child, leaf(40., 30.)).unwrap();
    tree.layout(smaller).unwrap();
    assert_eq!(calls.get(), 3);
    assert_eq!(tree.element_bounds(child).unwrap().origin.x, 30.);
}
