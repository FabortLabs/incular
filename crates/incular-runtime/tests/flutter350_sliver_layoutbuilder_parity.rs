//! Observable Flutter 3.50.0 SliverLayoutBuilder behavior.
use incular_config::{Axis, Constraints, EdgeInsets};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Rect, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_scroll::{SliverConstraints, SliverGeometry};
use incular_widgets::{
    CustomScrollView, Directionality, GestureDetector, MediaQuery, MediaQueryData, Padding,
    ScrollController, SizedBox, Sliver, SliverLayoutBuilder, SliverPadding, SliverToBoxAdapter,
    TextDirection, Widget,
    internal::{Key, RenderSliver, SliverChildId, SliverLayout, SliverScrollDependency},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

type GeometrySample = Rc<Cell<Option<(SliverConstraints, SliverGeometry)>>>;

struct RecordGeometry<S>(S, GeometrySample);

impl<S: Sliver> Sliver for RecordGeometry<S> {
    fn build(&self, scroll: &ScrollController) -> Widget {
        self.0.build(scroll)
    }

    fn create_render_sliver(
        &self,
        scroll: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(RecordLayout(
            self.0.create_render_sliver(scroll, axis, reverse),
            self.1.clone(),
        ))
    }
}

struct RecordLayout(Box<dyn RenderSliver>, GeometrySample);

impl RenderSliver for RecordLayout {
    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let result = self.0.perform_layout(constraints);
        self.1.set(Some((constraints, result.geometry)));
        result
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        self.0.set_child_extent(child, extent)
    }

    fn invalidate_child_measurement(&mut self, child: SliverChildId) {
        self.0.invalidate_child_measurement(child);
    }

    fn revision(&self) -> u64 {
        self.0.revision()
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        self.0.scroll_layout_dependency()
    }
}
fn fixed(key: u64, h: f32) -> Widget {
    Widget::from(SizedBox::new().height(h)).with_key(Key::Value(key))
}
fn adapter(child: impl Into<Widget>) -> Box<dyn Sliver> {
    Box::new(SliverToBoxAdapter::new(child))
}
fn viewport(
    scroll: &ScrollController,
    children: impl IntoIterator<Item = Box<dyn Sliver>>,
    padded: bool,
) -> Widget {
    let view: Widget = CustomScrollView::new(children)
        .controller(scroll.clone())
        .into();
    let view = if padded {
        Padding::all(50., view).into()
    } else {
        view
    };
    Directionality::new(TextDirection::Ltr, view).into()
}
struct Host {
    runtime: Runtime,
    now: Instant,
}
impl Host {
    fn new(scene: Widget) -> Self {
        let mut host = Self {
            runtime: Runtime::new(scene).unwrap(),
            now: Instant::now(),
        };
        host.frame();
        host
    }
    fn frame(&mut self) {
        self.runtime
            .run_frame_at(Constraints::tight(VIEW), self.now)
            .unwrap();
        self.now += Duration::from_millis(16);
    }
    fn change(&mut self, scene: Widget) {
        let root = self.runtime.tree().root().unwrap();
        self.runtime.schedule_update(root, scene).unwrap();
        self.frame();
    }
    fn bounds(&self, which: u64) -> Rect {
        let tree = self.runtime.tree();
        tree.element_bounds(
            tree.element_with_key(&Key::Value(which))
                .expect("mounted child"),
        )
        .unwrap()
    }
    fn tap(&mut self, n: u64, position: Offset) {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            self.runtime.handle_input_at(
                InputEvent::PointerWithMetadata {
                    pointer: n,
                    device: 0,
                    kind: PointerDeviceKind::Touch,
                    buttons: if phase == PointerPhase::Down {
                        PRIMARY_POINTER_BUTTON
                    } else {
                        0
                    },
                    button: Some(PRIMARY_POINTER_BUTTON),
                    sample: PointerSampleMetadata::EMPTY,
                    phase,
                    position,
                },
                self.now,
            );
            self.now += Duration::from_millis(4);
        }
        self.frame();
    }
}

#[test]
fn nested_sliver_layout_builders_forward_constraints_and_the_full_child_geometry() {
    let constraints = Rc::new(RefCell::new([None, None]));
    let insets = EdgeInsets::only(1., 2., 3., 4.);
    let outer = || {
        SliverLayoutBuilder::sliver({
            let constraints = constraints.clone();
            move |outer| {
                constraints.borrow_mut()[0] = Some(outer);
                Box::new(SliverLayoutBuilder::sliver({
                    let constraints = constraints.clone();
                    move |inner| {
                        constraints.borrow_mut()[1] = Some(inner);
                        Box::new(SliverPadding::empty(insets))
                    }
                }))
            }
        })
    };
    let scroll = ScrollController::new();
    let tail_constraints = Rc::new(Cell::new(None));
    let tail = SliverLayoutBuilder::new({
        let tail_constraints = tail_constraints.clone();
        move |current| {
            tail_constraints.set(Some(current));
            fixed(209, 10.)
        }
    });
    let slivers: [Box<dyn Sliver>; 2] = [Box::new(outer()), Box::new(tail)];
    let host = Host::new(viewport(&scroll, slivers, false));
    let [outer_seen, inner_seen] = *constraints.borrow();
    let actual = outer_seen.unwrap();
    assert_eq!(Some(actual), inner_seen);
    assert_eq!(actual.cross_axis_extent, 800.);
    assert_eq!(actual.remaining_paint_extent, 600.);
    assert_eq!(tail_constraints.get().unwrap().preceding_scroll_extent, 6.);
    assert_eq!(tail_constraints.get().unwrap().remaining_paint_extent, 594.);
    assert_eq!(host.bounds(209).origin.y, 6.);

    let mut outer_render = outer().create_render_sliver(&scroll, Axis::Vertical, false);
    let mut inner_render =
        SliverLayoutBuilder::sliver(move |_| Box::new(SliverPadding::empty(insets)))
            .create_render_sliver(&scroll, Axis::Vertical, false);
    let mut child_render =
        SliverPadding::empty(insets).create_render_sliver(&scroll, Axis::Vertical, false);
    let outer_result = outer_render.perform_layout(actual);
    let inner_result = inner_render.perform_layout(actual);
    let child_result = child_render.perform_layout(actual);
    assert_eq!(outer_result.geometry.scroll_extent, 6.);
    assert_eq!(outer_result.geometry, child_result.geometry);
    assert_eq!(outer_result.geometry, inner_result.geometry);
    assert!(outer_result.children.is_empty());
}

#[test]
fn nested_builder_switches_sliver_type_on_new_constraints_and_skips_identical_ones() {
    let builds = Rc::new(Cell::new(0));
    let builder = SliverLayoutBuilder::sliver({
        let builds = builds.clone();
        move |constraints| {
            builds.set(builds.get() + 1);
            if constraints.scroll_offset == 0. {
                Box::new(SliverPadding::empty(EdgeInsets::only(1., 2., 3., 4.)))
            } else {
                Box::new(SliverToBoxAdapter::new(fixed(210, 200.)))
            }
        }
    });
    let scroll = ScrollController::new();
    let slivers: [Box<dyn Sliver>; 2] = [Box::new(builder), adapter(fixed(211, 1000.))];
    let mut host = Host::new(viewport(&scroll, slivers, false));
    assert_eq!(builds.get(), 1);
    assert_eq!(host.bounds(211).origin.y, 6.);
    host.frame();
    assert_eq!(builds.get(), 1);

    let _ = scroll.jump_to(15.);
    host.frame();
    assert_eq!(builds.get(), 2);
    assert_eq!(host.bounds(210).size.height, 200.);
    assert_eq!(host.bounds(211).origin.y, 185.);
    host.frame();
    assert_eq!(builds.get(), 2);
}

#[test]
fn consecutive_builders_see_reduced_remaining_viewport_extent() {
    let first = (GeometrySample::default(), GeometrySample::default());
    let second = (GeometrySample::default(), GeometrySample::default());
    let make_builder = |insets, samples: &(GeometrySample, GeometrySample)| -> Box<dyn Sliver> {
        let child_record = samples.1.clone();
        let builder = SliverLayoutBuilder::sliver(move |_| {
            Box::new(RecordGeometry(
                SliverPadding::empty(insets),
                child_record.clone(),
            ))
        });
        Box::new(RecordGeometry(builder, samples.0.clone()))
    };
    let slivers = [
        make_builder(EdgeInsets::only(1., 2., 3., 4.), &first),
        make_builder(EdgeInsets::only(5., 7., 11., 13.), &second),
        adapter(fixed(2, 10.)),
    ];
    let host = Host::new(viewport(&ScrollController::new(), slivers, false));
    for ((parent, child), available, extent) in [(first, 600., 6.), (second, 594., 20.)] {
        let (constraints, geometry) = parent.get().unwrap();
        assert_eq!(
            (
                constraints.cross_axis_extent,
                constraints.remaining_paint_extent
            ),
            (800., available)
        );
        assert_eq!(geometry.scroll_extent, extent);
        assert_eq!(child.get().unwrap(), (constraints, geometry));
    }
    assert_eq!(host.bounds(2).origin.y, 26.);
}

#[test]
fn stateful_box_adapter_updates_measured_extent_and_scroll_range() {
    let value = Rc::new(Cell::new(Size::new(10., 20.)));
    let revision = Rc::new(Cell::new(0u64));
    let child = Widget::stateful_builder(revision.clone(), {
        let value = value.clone();
        move |_| {
            let size = value.get();
            Widget::from(SizedBox::new().width(size.width).height(size.height))
                .with_key(Key::Value(1))
        }
    });
    let scroll = ScrollController::new();
    let geometry = GeometrySample::default();
    let sliver: Box<dyn Sliver> = Box::new(RecordGeometry(
        SliverLayoutBuilder::sliver(move |_| adapter(child.clone())),
        geometry.clone(),
    ));
    let mut host = Host::new(viewport(&scroll, [sliver], false));
    let read = |host: &Host| {
        let (_, layout) = geometry.get().unwrap();
        (
            host.bounds(1).size,
            layout.scroll_extent,
            layout.paint_extent,
            scroll.max_offset(),
        )
    };
    let leaf = host
        .runtime
        .tree()
        .element_with_key(&Key::Value(1))
        .unwrap();
    let mut results = vec![read(&host)];
    for (tick, size) in [(1, Size::new(100., 200.)), (2, Size::new(900., 900.))] {
        value.set(size);
        revision.set(tick);
        host.frame();
        results.push(read(&host));
        assert_eq!(
            host.runtime.tree().element_with_key(&Key::Value(1)),
            Some(leaf)
        );
    }
    assert_eq!(
        results,
        [
            (Size::new(800., 20.), 20., 20., 0.),
            (Size::new(800., 200.), 200., 200., 0.),
            (Size::new(800., 900.), 900., 600., 300.)
        ]
    );
}

#[test]
fn no_read_of_media_query_does_not_reinvoke_sliver_builder() {
    let count = Rc::new(Cell::new(0));
    let seen = count.clone();
    let sliver: Box<dyn Sliver> = Box::new(SliverLayoutBuilder::new(move |_| {
        seen.set(seen.get() + 1);
        SizedBox::shrink()
    }));
    let target = viewport(&ScrollController::new(), [sliver], false);
    let context = |viewport| {
        Widget::from(MediaQuery::new(
            MediaQueryData {
                viewport,
                ..MediaQueryData::default()
            },
            target.clone(),
        ))
    };
    assert_eq!(count.get(), 0);
    let mut host = Host::new(context(Size::new(400., 300.)));
    assert_eq!(count.get(), 1);
    host.change(context(Size::new(300., 400.)));
    assert_eq!(count.get(), 1);
}

#[test]
fn inherited_media_query_reinvokes_only_its_sliver_builder_reader() {
    for reads_inherited in [true, false] {
        let builds = Rc::new(RefCell::new(Vec::new()));
        let sliver: Box<dyn Sliver> = Box::new(SliverLayoutBuilder::with_context({
            let builds = builds.clone();
            move |context, constraints| {
                let inherited = reads_inherited
                    .then(|| context.depend_on::<MediaQueryData>().unwrap().viewport);
                builds.borrow_mut().push((inherited, constraints));
                SizedBox::shrink()
            }
        }));
        let target = viewport(&ScrollController::new(), [sliver], false);
        let scene = |viewport| {
            Widget::from(MediaQuery::new(
                MediaQueryData {
                    viewport,
                    ..MediaQueryData::default()
                },
                target.clone(),
            ))
        };
        let (first, second) = (Size::new(400., 300.), Size::new(300., 400.));
        assert!(builds.borrow().is_empty());
        let mut host = Host::new(scene(first));
        assert_eq!(builds.borrow().len(), 1);
        assert_eq!(builds.borrow()[0].0, reads_inherited.then_some(first));
        host.change(scene(second));
        let builds = builds.borrow();
        assert_eq!(builds.len(), if reads_inherited { 2 } else { 1 });
        if reads_inherited {
            assert_eq!(builds[1].0, Some(second));
            assert_eq!(builds[0].1, builds[1].1);
        }
        assert_eq!(builds[0].1.cross_axis_extent, 800.);
        assert_eq!(builds[0].1.remaining_paint_extent, 600.);
    }
}

fn top_pair(tail: f32) -> ([f32; 2], [f32; 2], f32) {
    let scroll = ScrollController::new();
    let mut slivers = vec![
        adapter(fixed(0, 300.)),
        Box::new(SliverLayoutBuilder::new(|_| fixed(1, 200.))),
        adapter(fixed(2, 100.)),
    ];
    if tail > 0. {
        slivers.push(adapter(fixed(3, tail)));
    }
    let mut host = Host::new(viewport(&scroll, slivers, false));
    let pos = |host: &Host| {
        [
            host.bounds(1).origin.y + 100.,
            host.bounds(2).origin.y + 100.,
        ]
    };
    assert_eq!([host.bounds(1).origin.x, host.bounds(2).origin.x], [0., 0.]);
    let start = pos(&host);
    scroll.jump_to(100.);
    host.frame();
    assert_eq!([host.bounds(1).origin.x, host.bounds(2).origin.x], [0., 0.]);
    (start, pos(&host), scroll.offset())
}

#[test]
fn local_to_global_preserves_programmatic_reveal_even_at_equal_content_extent() {
    assert_eq!(
        top_pair(100.),
        ([400., 600.], [300., 500.], 100.),
        "in-range transform control"
    );
    let (start, after, offset) = top_pair(0.);
    assert_eq!(start, [400., 600.]);
    assert_eq!(after, [300., 500.], "actual controller offset {offset}");
}

fn tap_scene(
    scroll: &ScrollController,
    hits: &Rc<RefCell<Vec<usize>>>,
    h: f32,
    padded: bool,
) -> Widget {
    let child = |index| {
        let hits = hits.clone();
        Widget::from(
            GestureDetector::new(Widget::box_(Size::new(100., h), Color::WHITE))
                .on_tap(move || hits.borrow_mut().push(index)),
        )
    };
    let second = child(1);
    viewport(
        scroll,
        [
            adapter(child(0)),
            Box::new(SliverLayoutBuilder::new(move |_| second.clone())),
            adapter(child(2)),
        ],
        padded,
    )
}

#[test]
fn hits_reach_box_adapter_before_after_scroll_and_not_outside_viewport() {
    let scroll = ScrollController::new();
    let hits = Rc::new(RefCell::new(Vec::new()));
    let mut host = Host::new(tap_scene(&scroll, &hits, 200., true));
    for (p, y) in [150., 350., 460.].into_iter().enumerate() {
        host.tap(p as u64 + 1, Offset::new(300., y));
    }
    let first = hits.take();
    scroll.jump_to(100.);
    host.frame();
    for (p, y) in [50., 250., 450.].into_iter().enumerate() {
        host.tap(p as u64 + 4, Offset::new(300., y));
    }
    let scrolled = hits.take();
    for (p, point) in [
        Offset::new(300., 1.),
        Offset::new(300., 599.),
        Offset::new(1., 100.),
        Offset::new(799., 100.),
    ]
    .into_iter()
    .enumerate()
    {
        host.tap(p as u64 + 7, point);
    }
    let outside = hits.take();
    host.change(tap_scene(&scroll, &hits, 100., false));
    host.tap(11, Offset::new(300., 301.));
    assert_eq!(
        (first, scrolled, outside, hits.take()),
        (vec![0, 1, 2], vec![0, 1, 2], vec![], vec![])
    );
}

#[test]
fn globally_keyed_layoutbuilder_becoming_kept_alive_retains_the_focused_editor() {
    use incular_text::TextEditingController;
    use incular_widgets::{
        EditableText, FocusNode, GlobalKey, LayoutBuilder, SliverChildListDelegate, SliverList,
    };

    let controller = TextEditingController::with_text("X");
    let focus = FocusNode::new();
    let parent_key = Key::from(GlobalKey::new());
    let editor_key = Key::Value(72);
    let target = Widget::from(SizedBox::new().child(LayoutBuilder::new({
        let (controller, focus, editor_key) =
            (controller.clone(), focus.clone(), editor_key.clone());
        move |_, _| {
            Widget::from(
                EditableText::new(controller.clone())
                    .focus_node(focus.clone())
                    .text_direction(TextDirection::Ltr)
                    .size(Size::new(200., 40.)),
            )
            .with_key(editor_key.clone())
        }
    })))
    .with_key(parent_key.clone());
    let scroll = ScrollController::new();
    let scene = |lead| {
        let children = SliverChildListDelegate::new([fixed(70, lead), target.clone()])
            .add_repaint_boundaries(false)
            .add_semantic_indexes(false);
        let items: Box<dyn Sliver> = Box::new(SliverList::delegate(children));
        viewport(&scroll, [items], false)
    };
    let mut host = Host::new(scene(60.));
    let ids = |host: &Host| {
        let tree = host.runtime.tree();
        (
            tree.element_with_key(&parent_key),
            tree.element_with_key(&editor_key),
        )
    };
    let initial = ids(&host);
    assert!(initial.0.is_some() && initial.1.is_some());
    assert_eq!(host.bounds(72).origin.y, 60.);
    assert!(!focus.has_focus());

    // The source requests focus and immediately pumps the replacement
    // viewport; it does not lay out another frame at the old size first.
    focus.request_focus();
    host.change(scene(6000.));
    let window = host.runtime.tree().sliver_viewport_diagnostics().unwrap();
    assert_eq!(window.scroll_offset, 0.);
    assert!(window.viewport_extent + window.cache_extent < 6000.);
    assert!(scroll.max_offset() >= 5400.);
    assert_eq!(ids(&host), initial);
    assert_eq!(host.runtime.focused_element(), initial.1);
    assert_eq!(controller.text(), "X");

    // Return the parked item to the active part of the viewport. It
    // must be the very same rendered editor and still have input focus.
    host.change(scene(60.));
    assert_eq!(ids(&host), initial);
    assert!(focus.has_primary_focus());
    assert_eq!(host.bounds(72).origin.y, 60.);

    // Without a focused editor, the same offscreen item can be evicted.
    focus.unfocus();
    host.frame();
    assert!(!focus.has_focus());
    host.change(scene(6000.));
    assert_eq!(ids(&host), (None, None));
}

fn measurable_prefixes(
    record: &Rc<RefCell<Vec<Option<incular_widgets::SliverConstraints>>>>,
) -> Vec<Box<dyn Sliver>> {
    let count = record.borrow().len();
    (0..count)
        .map(|which| {
            let record = record.clone();
            Box::new(SliverLayoutBuilder::new(move |constraints| {
                record.borrow_mut()[which] = Some(constraints);
                fixed(which as u64, 150.)
            })) as Box<dyn Sliver>
        })
        .collect()
}

#[test]
fn the_first_laid_out_sliver_observes_zero_preceding_scroll_extent() {
    let record = Rc::new(RefCell::new(vec![None]));
    let host = Host::new(viewport(
        &ScrollController::new(),
        measurable_prefixes(&record),
        false,
    ));
    let first = record.borrow()[0].unwrap();
    assert_eq!(first.preceding_scroll_extent, 0.);
    assert_eq!(first.scroll_offset, 0.);
    assert_eq!(host.bounds(0).size, Size::new(800., 150.));
}

#[test]
fn three_slivers_accumulate_their_full_preceding_scroll_extents() {
    let record = Rc::new(RefCell::new(vec![None; 3]));
    let host = Host::new(viewport(
        &ScrollController::new(),
        measurable_prefixes(&record),
        false,
    ));
    let record = record.borrow();
    assert_eq!(
        record
            .iter()
            .map(|item| item.unwrap().preceding_scroll_extent)
            .collect::<Vec<_>>(),
        [0., 150., 300.],
    );
    assert_eq!(host.bounds(2).origin.y, 300.);
}

#[test]
fn changing_the_real_scroll_position_does_not_change_the_sliver_prefix_sum() {
    let record = Rc::new(RefCell::new(vec![None; 3]));
    let controller = ScrollController::new();
    let scene = viewport(&controller, measurable_prefixes(&record), false);
    let mut runtime = Runtime::new(scene).unwrap();
    // Flutter's fixed test offset can sit outside its scroll range. Use a
    // shorter real viewport so the mounted controller can actually reach 100.
    let bounds = Constraints::tight(Size::new(800., 300.));
    runtime.run_frame(bounds).unwrap();
    assert_eq!(record.borrow()[2].unwrap().preceding_scroll_extent, 300.);
    assert!(controller.jump_to(100.));
    runtime.run_frame(bounds).unwrap();
    assert_eq!(controller.offset(), 100.);
    let record = record.borrow();
    assert_eq!(record[0].unwrap().scroll_offset, 100.);
    assert_eq!(record[1].unwrap().scroll_offset, 0.);
    assert_eq!(record[2].unwrap().preceding_scroll_extent, 300.);
    let tree = runtime.tree();
    let third = tree.element_with_key(&Key::Value(2)).unwrap();
    assert_eq!(tree.element_bounds(third).unwrap().origin.y, 200.);
}

#[test]
fn a_nested_sliver_builder_reuses_matching_keys_but_rebuilds_a_replacement_key() {
    let controller = ScrollController::new();
    let calls = Rc::new(Cell::new(0));
    let inner = SliverLayoutBuilder::sliver({
        let calls = calls.clone();
        move |_| {
            calls.set(calls.get() + 1);
            adapter(fixed(210, 100.))
        }
    });
    let scene = |key: u64| {
        let inner = inner.clone();
        let outer: Box<dyn Sliver> = Box::new(SliverLayoutBuilder::sliver(move |_| {
            Box::new(inner.clone().with_key(key))
        }));
        viewport(&controller, [outer], false)
    };

    let mut host = Host::new(scene(1));
    let settled = calls.get();
    assert!(settled >= 1);
    assert_eq!(host.bounds(210).size.height, 100.);
    let lease = controller.attachment_id();
    host.change(scene(1));
    assert_eq!(
        calls.get(),
        settled,
        "a compatible key keeps the cached result"
    );
    host.change(scene(2));
    assert!(
        calls.get() > settled,
        "a new key must not inherit the old builder state"
    );
    assert_eq!(host.bounds(210).size.height, 100.);
    assert_eq!(controller.attachment_id(), lease);
    host.runtime.tree().verify_invariants().unwrap();
}

#[test]
fn direct_keyed_builder_state_follows_the_sliver_when_reordered() {
    use incular_widgets::GlobalKey;

    let left_key = GlobalKey::new();
    let right_key = GlobalKey::new();
    let controller = ScrollController::new();
    let left_calls = Rc::new(Cell::new(0));
    let right_calls = Rc::new(Cell::new(0));
    let tracked = |counter: Rc<Cell<usize>>| {
        SliverLayoutBuilder::sliver(move |_| {
            counter.set(counter.get() + 1);
            adapter(SizedBox::shrink())
        })
    };
    let left = tracked(left_calls.clone());
    let right = tracked(right_calls.clone());
    let scene = |reverse| {
        let a: Box<dyn Sliver> = Box::new(left.clone().with_key(left_key));
        let b: Box<dyn Sliver> = Box::new(right.clone().with_key(right_key));
        let slivers = if reverse { [b, a] } else { [a, b] };
        viewport(&controller, slivers, false)
    };
    let mut host = Host::new(scene(false));
    let initial = (left_calls.get(), right_calls.get());
    assert!(initial.0 >= 1 && initial.1 >= 1);
    let lease = controller.attachment_id();

    host.change(scene(true));

    assert_eq!(
        (left_calls.get(), right_calls.get()),
        initial,
        "unchanged constraints should keep each key's cached result at its new position"
    );
    assert_eq!(controller.attachment_id(), lease);
    assert_eq!(controller.offset(), 0.);
    host.runtime.tree().verify_invariants().unwrap();
}

#[test]
fn globally_keyed_padding_moves_between_layout_builders_with_flutters_insets() {
    let controller = ScrollController::new();
    let keys = [
        incular_widgets::GlobalKey::new(),
        incular_widgets::GlobalKey::new(),
    ];
    let preceding = Rc::new(Cell::new([f32::NAN; 4]));
    let scene = |key_order: [Option<usize>; 3]| {
        let slivers = key_order
            .into_iter()
            .chain([None])
            .enumerate()
            .map(|(slot, index)| {
                let key = index.map(|index| keys[index]);
                let preceding = preceding.clone();
                let outer = SliverLayoutBuilder::sliver(move |constraints| -> Box<dyn Sliver> {
                    let mut samples = preceding.get();
                    samples[slot] = constraints.preceding_scroll_extent;
                    preceding.set(samples);
                    let insets = match slot {
                        0 => EdgeInsets::only(1., 2., 3., 4.),
                        1 | 2 => EdgeInsets::only(5., 7., 11., 13.),
                        _ => EdgeInsets::ZERO,
                    };
                    let padding = SliverPadding::empty(insets);
                    match key {
                        Some(key) => Box::new(padding.with_key(key)),
                        None => Box::new(padding),
                    }
                });
                Box::new(outer) as Box<dyn Sliver>
            });
        viewport(&controller, slivers, false)
    };
    let mut host = Host::new(scene([Some(0), Some(1), None]));
    assert_eq!(preceding.get(), [0., 6., 26., 46.]);
    let lease = controller.attachment_id();
    host.change(scene([Some(1), None, Some(0)]));
    assert_eq!(preceding.get(), [0., 6., 26., 46.]);
    assert_eq!(controller.attachment_id(), lease);
    assert_eq!(controller.offset(), 0.);
    host.runtime.tree().verify_invariants().unwrap();
}

#[test]
fn globally_keyed_padding_keeps_its_nested_builder_state_across_layout_builders() {
    let keys = [
        incular_widgets::GlobalKey::new().into(),
        incular_widgets::GlobalKey::new().into(),
    ];
    let (initial, moved, reversed, returned) = move_between_layout_builders(keys);
    assert_eq!(
        moved, initial,
        "both early and late claims must keep the cached builders"
    );
    assert_eq!(
        reversed, initial,
        "a move back must also keep the cached builders"
    );
    assert_eq!(
        returned,
        [initial[0] + 1, initial[1]],
        "an absent key must not retain a stale cached builder"
    );
}

#[test]
fn local_padding_keys_do_not_adopt_state_from_other_layout_builders() {
    let keys = [Key::Value(1), Key::Value(2)];
    let (initial, moved, reversed, _) = move_between_layout_builders(keys);
    assert_eq!(moved, [initial[0] + 1, initial[1] + 1]);
    assert_eq!(reversed, [moved[0] + 1, moved[1] + 1]);
}

fn move_between_layout_builders(
    keys: [Key; 2],
) -> ([usize; 2], [usize; 2], [usize; 2], [usize; 2]) {
    let controller = ScrollController::new();
    let calls = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
    let counts = || [calls[0].get(), calls[1].get()];
    let inner = calls.clone().map(|counter| {
        SliverLayoutBuilder::sliver(move |_| {
            counter.set(counter.get() + 1);
            Box::new(SliverPadding::empty(EdgeInsets::ZERO))
        })
    });
    let scene = |which: [Option<usize>; 3]| {
        let slivers = which.into_iter().map(|index| {
            let selected = index.map(|index| (inner[index].clone(), keys[index].clone()));
            let outer = SliverLayoutBuilder::sliver(move |_| -> Box<dyn Sliver> {
                if let Some((inner, key)) = &selected {
                    Box::new(
                        SliverPadding::new(EdgeInsets::ZERO, inner.clone()).with_key(key.clone()),
                    )
                } else {
                    Box::new(SliverPadding::empty(EdgeInsets::ZERO))
                }
            });
            Box::new(outer) as Box<dyn Sliver>
        });
        viewport(&controller, slivers, false)
    };
    let mut host = Host::new(scene([Some(0), Some(1), None]));
    let initial = counts();
    assert_eq!(initial, [1, 1]);
    let lease = controller.attachment_id();

    host.change(scene([Some(1), None, Some(0)]));
    let moved = counts();
    host.frame();
    assert_eq!(counts(), moved);
    host.change(scene([Some(0), Some(1), None]));
    let reversed = counts();
    host.change(scene([None, Some(1), None]));
    assert_eq!(counts(), reversed);
    host.change(scene([Some(0), Some(1), None]));

    assert_eq!(controller.attachment_id(), lease);
    assert_eq!(controller.offset(), 0.);
    host.runtime.tree().verify_invariants().unwrap();
    (initial, moved, reversed, counts())
}

#[test]
fn a_scroll_correction_does_not_discard_a_released_global_sliver_before_its_new_slot() {
    #[derive(Clone)]
    struct CorrectionOnce(Rc<Cell<bool>>);

    impl Sliver for CorrectionOnce {
        fn build(&self, _: &ScrollController) -> Widget {
            SizedBox::shrink().into()
        }

        fn create_render_sliver(
            &self,
            _: &ScrollController,
            _: Axis,
            _: bool,
        ) -> Box<dyn RenderSliver> {
            Box::new(self.clone())
        }
    }

    impl RenderSliver for CorrectionOnce {
        fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
            let mut geometry = SliverGeometry::from_scroll_extent(constraints, 0.);
            if self.0.replace(false) {
                geometry = SliverGeometry {
                    scroll_offset_correction: Some(1.),
                    ..SliverGeometry::ZERO
                };
            }
            SliverLayout {
                geometry,
                children: Vec::new(),
                absorbed_overlap: 0.,
            }
        }
    }

    let controller = ScrollController::new();
    let key = incular_widgets::GlobalKey::new();
    let correction = Rc::new(Cell::new(false));
    let calls = Rc::new(Cell::new(0));
    let inner = SliverLayoutBuilder::sliver({
        let calls = calls.clone();
        move |_| {
            calls.set(calls.get() + 1);
            Box::new(SliverPadding::empty(EdgeInsets::ZERO))
        }
    });
    let scene = |move_after_correction: bool| {
        let slot = |owns_key| {
            let inner = inner.clone();
            Box::new(SliverLayoutBuilder::sliver(move |_| {
                if owns_key {
                    Box::new(SliverPadding::new(EdgeInsets::ZERO, inner.clone()).with_key(key))
                } else {
                    Box::new(SliverPadding::empty(EdgeInsets::ZERO))
                }
            })) as Box<dyn Sliver>
        };
        let slivers: [Box<dyn Sliver>; 4] = [
            Box::new(SliverPadding::empty(EdgeInsets::only(0., 1_000., 0., 0.))),
            slot(!move_after_correction),
            Box::new(CorrectionOnce(correction.clone())),
            slot(move_after_correction),
        ];
        viewport(&controller, slivers, false)
    };
    let mut host = Host::new(scene(false));
    assert_eq!(calls.get(), 1);
    correction.set(true);
    host.change(scene(true));
    // Both slots are beyond paint and cache. Their constraints remain
    // equivalent after the correction, so the adopted result need not rebuild.
    assert_eq!(calls.get(), 1);
    assert!(!correction.get());
    assert_eq!(controller.offset(), 1.);
    host.runtime.tree().verify_invariants().unwrap();
}

#[test]
fn centered_slivers_observe_physical_cross_axis_and_growth_relative_user_direction() {
    use SliverUserScrollDirection::{Forward, Idle, Reverse};
    use incular_config::AxisDirection;
    use incular_core::DragStartBehavior;
    use incular_scroll::{SliverGrowthDirection, SliverUserScrollDirection};

    let scroll = ScrollController::new();
    let seen = Rc::new(RefCell::new([None; 2]));
    let build = |index| {
        let seen = seen.clone();
        SliverLayoutBuilder::new(move |c| {
            seen.borrow_mut()[index] = Some(c);
            fixed(980 + index as u64, 1000.)
        })
    };
    let slivers: [Box<dyn Sliver>; 2] = [
        Box::new(SliverPadding::new(
            EdgeInsets::only(11., 0., 0., 0.),
            build(0),
        )),
        Box::new(build(1)),
    ];
    let scene = Directionality::new(
        TextDirection::Rtl,
        CustomScrollView::new(slivers)
            .controller(scroll.clone())
            .center(1)
            .anchor(0.5)
            .drag_start_behavior(DragStartBehavior::Down),
    );
    let mut host = Host::new(scene.into());
    let check = |before, after| {
        let [before_center, after_center] = seen.borrow().map(Option::unwrap);
        assert_eq!(before_center.axis_direction(), AxisDirection::Down);
        assert_eq!(before_center.cross_axis_direction, AxisDirection::Left);
        assert_eq!(after_center.cross_axis_direction, AxisDirection::Left);
        assert_eq!(
            before_center.growth_direction,
            SliverGrowthDirection::Reverse
        );
        assert_eq!(
            after_center.growth_direction,
            SliverGrowthDirection::Forward
        );
        assert_eq!(before_center.cross_axis_extent, 789.);
        assert_eq!(after_center.cross_axis_extent, 800.);
        assert_eq!(before_center.user_scroll_direction, before);
        assert_eq!(after_center.user_scroll_direction, after);
    };
    check(Idle, Idle);
    let send_touch = |host: &mut Host, phase, y| {
        host.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 17,
                device: 0,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Cancel {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::EMPTY,
                phase,
                position: Offset::new(400., y),
            },
            host.now,
        );
        host.frame();
    };
    send_touch(&mut host, PointerPhase::Down, 450.);
    send_touch(&mut host, PointerPhase::Move, 400.);
    assert_eq!(scroll.offset(), 50.);
    check(Forward, Reverse);

    send_touch(&mut host, PointerPhase::Move, 435.);
    assert_eq!(scroll.offset(), 15.);
    check(Reverse, Forward);

    send_touch(&mut host, PointerPhase::Cancel, 435.);
    assert!(scroll.jump_to(20.));
    host.frame();
    check(Idle, Idle);
}
