//! Mounted behavior, not a constructor or subscription-count benchmark.
use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, Transform as Matrix, time::Instant};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{Runtime, RuntimeWake, Signal};
use incular_widgets::{
    Center, ColoredBox, ConstrainedBox, Opacity, Semantics, SizedBox, Transform, Widget,
};
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

fn view() -> Constraints {
    Constraints::tight(Size::new(120., 80.))
}
fn frame(r: &mut Runtime) -> DisplayList {
    r.run_frame(view()).unwrap().0
}
fn bounds(r: &Runtime) -> Option<Rect> {
    r.tree()
        .semantics()
        .iter()
        .find_map(|(_, n)| (n.label.as_deref() == Some("patch")).then_some(n.bounds))
}
fn alpha(list: &DisplayList) -> Option<f32> {
    list.expanded().commands().iter().find_map(|c| match c {
        PaintCommand::PushOpacity { alpha, .. } => Some(*alpha),
        _ => None,
    })
}
fn fill(list: &DisplayList) -> Option<Color> {
    list.expanded().commands().iter().find_map(|c| match c {
        PaintCommand::Rect { color, .. } => Some(*color),
        _ => None,
    })
}
fn patch() -> Widget {
    Semantics::new(ColoredBox::empty(Color::BLACK))
        .label("patch")
        .into()
}
#[test]
fn mounted_updates_skip_descriptors_and_only_run_required_phases() {
    for direct in [false, true] {
        let color = Signal::new(Color::BLACK);
        let opacity = Signal::new(1_f32);
        let offset = Signal::new(Offset::ZERO);
        let matrix = Signal::new(Matrix::IDENTITY);
        let size = Signal::new(Constraints::tight(Size::new(20., 20.)));
        let builds = Rc::new(Cell::new(0));
        let mut runtime = Runtime::new(Center::new(patch()).into()).unwrap();
        let root = runtime.tree().root().unwrap();
        runtime
            .register_builder(root, {
                let (color, opacity, offset, matrix, size, builds) = (
                    color.clone(),
                    opacity.clone(),
                    offset.clone(),
                    matrix.clone(),
                    size.clone(),
                    builds.clone(),
                );
                move || {
                    builds.set(builds.get() + 1);
                    let paint = if direct {
                        ColoredBox::bound(&color)
                    } else {
                        ColoredBox::empty(color.get())
                    };
                    let label = Semantics::new(paint).label("patch");
                    let sized: Widget = if direct {
                        ConstrainedBox::bound(&size, label)
                    } else {
                        ConstrainedBox::new(size.get(), label).into()
                    };
                    let faded = if direct {
                        Opacity::bound(&opacity, sized)
                    } else {
                        Opacity::new(opacity.get(), sized)
                    };
                    let scaled = if direct {
                        Transform::bound(&matrix, faded)
                    } else {
                        Transform::new(matrix.get(), faded)
                    };
                    let moved = if direct {
                        Transform::bound_translation(&offset, scaled)
                    } else {
                        Transform::translation(offset.get(), scaled)
                    };
                    Center::new(moved).into()
                }
            })
            .unwrap();
        frame(&mut runtime);
        let initial = builds.get();
        let before = runtime.tree().diagnostics();
        let hit = runtime.tree().hit_test(Offset::new(55., 35.)).unwrap();
        for i in 0..32 {
            let x = if i % 2 == 0 { 8. } else { 0. };
            let scale = if i % 2 == 0 { 0.5 } else { 1. };
            let a = if i % 2 == 0 { 0.5 } else { 0.75 };
            offset.set(Offset::new(-5., 0.));
            offset.set(Offset::new(x, 0.));
            matrix.set(Matrix::scale(scale));
            opacity.set(a);
            assert!(runtime.frame_requested());
            let scene = frame(&mut runtime);
            assert_eq!(alpha(&scene), Some((a * 255.).round() / 255.));
            assert_eq!(
                bounds(&runtime),
                Some(Rect::from_origin_size(
                    Offset::new(50. + x, 30.),
                    Size::new(20. * scale, 20. * scale)
                ))
            );
            assert_eq!(runtime.tree().hit_test(Offset::new(60., 35.)), Some(hit));
            assert_eq!(
                runtime.tree().hit_test(Offset::new(55., 35.)) == Some(hit),
                i % 2 == 1
            );
        }
        let moved = runtime.tree().diagnostics();
        if direct {
            assert_eq!(moved.layouts, before.layouts);
            assert_eq!(moved.paints, before.paints);
            assert_eq!(
                moved.compositor_only_updates - before.compositor_only_updates,
                96
            );
        }
        for i in 0..16 {
            let next = if i % 2 == 0 {
                Color::WHITE
            } else {
                Color::BLACK
            };
            color.set(next);
            assert_eq!(fill(&frame(&mut runtime)), Some(next));
        }
        let painted = runtime.tree().diagnostics();
        if direct {
            assert_eq!(painted.layouts, moved.layouts);
            assert_eq!(painted.paints - moved.paints, 16);
            assert_eq!(
                painted.compositor_only_updates,
                moved.compositor_only_updates
            );
        }
        for i in 1..=8 {
            let width = 20. + 2. * i as f32;
            size.set(Constraints::tight(Size::new(width, 20.)));
            frame(&mut runtime);
            assert_eq!(
                bounds(&runtime),
                Some(Rect::from_origin_size(
                    Offset::new(60. - width / 2., 30.),
                    Size::new(width, 20.)
                ))
            );
        }
        let after = runtime.tree().diagnostics();
        assert!(after.layouts > painted.layouts);
        assert_eq!(builds.get() - initial, if direct { 0 } else { 56 });
        if direct {
            assert_eq!(after.rebuilds, before.rebuilds);
        }
        eprintln!(
            "direct={direct}: builds {}, motion layouts {} paints {} layer changes {}, color layouts {} paints {}, resize layouts {}",
            builds.get() - initial,
            moved.layouts - before.layouts,
            moved.paints - before.paints,
            moved.compositor_only_updates - before.compositor_only_updates,
            painted.layouts - moved.layouts,
            painted.paints - moved.paints,
            after.layouts - painted.layouts
        );
    }
}

#[derive(Default)]
struct Wakes(AtomicUsize);
impl RuntimeWake for Wakes {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn shared_descriptor_has_independent_wakes_rebinds_and_releases() {
    let a = Signal::new(0.5_f32);
    let b = Signal::new(0.75_f32);
    let shared: Widget = SizedBox::expand().child(Opacity::bound(&a, patch())).into();
    a.set(0.25);
    let mut first = Runtime::new(shared.clone()).unwrap();
    let mut second = Runtime::new(shared.clone()).unwrap();
    let host = Arc::new(Wakes::default());
    first.set_wake_handler(host.clone());
    for r in [&mut first, &mut second] {
        assert_eq!(alpha(&frame(r)), Some(64. / 255.));
    }
    assert_eq!(a.dependent_count(), 2);
    let n = host.0.load(Ordering::SeqCst);
    a.set(0.1);
    a.set(0.75);
    assert_eq!(host.0.load(Ordering::SeqCst), n + 1);
    assert_eq!(alpha(&frame(&mut second)), Some(191. / 255.));
    assert!(first.frame_requested());
    assert!(!second.frame_requested());
    assert_eq!(alpha(&frame(&mut first)), Some(191. / 255.));
    let child = first.tree().children(first.tree().root().unwrap()).unwrap()[0];
    first
        .schedule_update(child, Opacity::bound(b.clone(), patch()).into())
        .unwrap();
    frame(&mut first);
    assert_eq!((a.dependent_count(), b.dependent_count()), (1, 1));
    a.set(0.);
    assert!(!first.frame_requested());
    assert!(second.frame_requested());
    b.set(0.25);
    first
        .schedule_update(child, Opacity::bound(&b, patch()).alpha(0.5).into())
        .unwrap();
    assert_eq!(alpha(&frame(&mut first)), Some(128. / 255.));
    assert_eq!(b.dependent_count(), 0);
    drop(second);
    assert_eq!(a.dependent_count(), 0);
    drop(shared);
}

#[test]
fn a_box_that_stops_reading_its_constraints_forgets_them() {
    let side = |side: f32| Constraints::tight(Size::new(side, side));
    let size = Signal::new(side(20.));
    let bound = || Center::new(ConstrainedBox::bound(&size, patch())).into();
    let fixed = |width| Center::new(ConstrainedBox::bound(side(width), patch())).into();
    let mut runtime = Runtime::new(fixed(20.)).unwrap();
    let width = |runtime: &mut Runtime| {
        frame(runtime);
        bounds(runtime).unwrap().size.width
    };
    assert_eq!(width(&mut runtime), 20.);
    let root = runtime.tree().root().unwrap();
    for _ in 0..2 {
        // The size stays the same, only where it comes from changes.
        runtime.schedule_update(root, bound()).unwrap();
        assert_eq!(width(&mut runtime), 20.);
        assert_eq!(size.dependent_count(), 1);
        size.set(side(30.));
        assert_eq!(width(&mut runtime), 30.);
        runtime.schedule_update(root, fixed(30.)).unwrap();
        assert_eq!(width(&mut runtime), 30.);
        assert_eq!(size.dependent_count(), 0);
        size.set(side(20.));
        assert!(!runtime.frame_requested());
        runtime.schedule_update(root, fixed(20.)).unwrap();
        assert_eq!(width(&mut runtime), 20.);
    }
}

#[test]
fn opacity_rounding_visibility_and_hidden_updates_preserve_input() {
    for keep in [false, true] {
        let a = Signal::new(1_f32);
        let color = Signal::new(Color::WHITE);
        let widget = Opacity::bound(&a, Semantics::new(ColoredBox::bound(&color)).label("patch"))
            .always_include_semantics(keep);
        let mut runtime = Runtime::new(widget.into()).unwrap();
        frame(&mut runtime);
        let hit = runtime.tree().hit_test(Offset::ZERO).unwrap();
        for x in [0.001, f32::NAN, -1., f32::INFINITY, 0.] {
            a.set(x);
            assert_eq!(fill(&frame(&mut runtime)), None);
            assert_eq!(bounds(&runtime).is_some(), keep);
            assert_eq!(runtime.tree().hit_test(Offset::ZERO), Some(hit));
        }
        color.set(Color::BLACK);
        assert_eq!(fill(&frame(&mut runtime)), None);
        a.set(0.5 / 255.);
        let scene = frame(&mut runtime);
        assert_eq!(alpha(&scene), Some(1. / 255.));
        assert_eq!(fill(&scene), Some(Color::BLACK));
        assert!(bounds(&runtime).is_some());
        a.set(2.);
        assert_eq!(alpha(&frame(&mut runtime)), Some(1.));
        let before = runtime.tree().diagnostics();
        a.set(1.);
        color.set(Color::WHITE);
        color.set(Color::BLACK);
        frame(&mut runtime);
        let after = runtime.tree().diagnostics();
        assert_eq!(
            after.compositor_only_updates,
            before.compositor_only_updates
        );
        assert_eq!(after.paints, before.paints);
        assert!(!a.set(1.));
        assert!(!runtime.frame_requested());
    }
}

#[test]
fn writes_between_phases_only_reach_unpublished_work() {
    let a = Signal::new(1_f32);
    let color = Signal::new(Color::WHITE);
    let geometry = Signal::new(Constraints::tight(Size::new(10., 10.)));
    let root = Center::new(ConstrainedBox::bound(
        &geometry,
        Opacity::bound(&a, ColoredBox::bound(&color)),
    ));
    let mut runtime = Runtime::new(root.into()).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree_mut();
    tree.layout(view()).unwrap();
    geometry.set(Constraints::tight(Size::new(30., 30.)));
    a.set(0.5);
    tree.update_compositor(Instant::now()).unwrap();
    color.set(Color::BLACK);
    let scene = tree.paint();
    assert_eq!(alpha(&scene), Some(128. / 255.));
    assert_eq!(fill(&scene), Some(Color::BLACK));
    assert!(tree.has_dirty_dependencies());
    let child = tree.children(tree.root().unwrap()).unwrap()[0];
    assert_eq!(tree.element_layout_size(child), Some(Size::new(10., 10.)));
    frame(&mut runtime);
    assert_eq!(
        runtime.tree().element_layout_size(child),
        Some(Size::new(30., 30.))
    );
}

#[test]
fn tap_writes_keep_an_ordinary_signal_reader_and_one_direct_edge() {
    use incular_core::{
        InputEvent, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, PointerSampleMetadata,
    };
    use incular_widgets::GestureDetector;
    let alpha = Signal::new(1_f32);
    let builds = Rc::new(Cell::new(0));
    let mut runtime = Runtime::new(SizedBox::expand().into()).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime
        .register_builder(root, {
            let alpha = alpha.clone();
            let builds = builds.clone();
            move || {
                builds.set(builds.get() + 1);
                let color = if alpha.get() == 1. {
                    Color::BLACK
                } else {
                    Color::WHITE
                };
                let child = GestureDetector::new(ColoredBox::empty(color)).on_tap({
                    let alpha = alpha.clone();
                    move || {
                        alpha.update(|v| *v = 0.5);
                    }
                });
                SizedBox::expand()
                    .child(Opacity::bound(&alpha, child))
                    .into()
            }
        })
        .unwrap();
    assert_eq!(fill(&frame(&mut runtime)), Some(Color::BLACK));
    assert_eq!(alpha.dependent_count(), 2);
    let n = builds.get();
    for (phase, buttons) in [
        (PointerPhase::Down, PRIMARY_POINTER_BUTTON),
        (PointerPhase::Up, 0),
    ] {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Touch,
                buttons,
                button: Some(PRIMARY_POINTER_BUTTON),
                position: Offset::new(25., 20.),
                phase,
                sample: PointerSampleMetadata::EMPTY,
            },
            Instant::now(),
        );
    }
    let list = frame(&mut runtime);
    assert_eq!(fill(&list), Some(Color::WHITE));
    assert_eq!(self::alpha(&list), Some(128. / 255.));
    assert_eq!(builds.get(), n + 1);
    assert_eq!(alpha.dependent_count(), 2);
    drop(runtime);
    assert_eq!(alpha.dependent_count(), 0);
}

#[test]
fn opt_out_of_moving_hits_does_not_freeze_semantic_bounds() {
    let offset = Signal::new(Offset::ZERO);
    let content = SizedBox::square(20.).child(patch());
    let mut runtime = Runtime::new(
        Center::new(Transform::bound_translation(&offset, content).transform_hit_tests(false))
            .into(),
    )
    .unwrap();
    frame(&mut runtime);
    let hit = runtime.tree().hit_test(Offset::new(51., 31.)).unwrap();
    offset.set(Offset::new(10., 5.));
    frame(&mut runtime);
    assert_eq!(runtime.tree().hit_test(Offset::new(51., 31.)), Some(hit));
    assert_eq!(
        bounds(&runtime),
        Some(Rect::from_origin_size(
            Offset::new(60., 35.),
            Size::new(20., 20.)
        ))
    );
}

#[test]
fn changing_constraints_notifies_only_dependent_layout_builders() {
    use incular_widgets::{Column, LayoutBuilder};
    let size = Signal::new(Constraints::tight(Size::new(24., 10.)));
    let dependent = Rc::new(Cell::new(0));
    let unrelated = Rc::new(Cell::new(0));
    let observe = |count: Rc<Cell<usize>>| {
        LayoutBuilder::new(move |_, _: Constraints| {
            count.set(count.get() + 1);
            ColoredBox::empty(Color::BLACK).into()
        })
    };
    let dynamic = ConstrainedBox::bound(&size, observe(dependent.clone()));
    let fixed = SizedBox::square(12.).child(observe(unrelated.clone()));
    let mut runtime = Runtime::new(Column::new([dynamic, fixed.into()]).into()).unwrap();
    frame(&mut runtime);
    let counts = (dependent.get(), unrelated.get());
    size.set(Constraints::tight(Size::new(24., 18.)));
    frame(&mut runtime);
    assert_eq!((dependent.get(), unrelated.get()), (counts.0 + 1, counts.1));
    size.update(|_| {});
    let before = runtime.tree().diagnostics();
    frame(&mut runtime);
    assert_eq!(runtime.tree().diagnostics().layouts, before.layouts);
    runtime.tree().verify_invariants().unwrap();
}

#[test]
fn list_does_not_freeze_a_bound_row_into_an_explicit_extent() {
    use incular_config::TextDirection;
    use incular_widgets::{Directionality, ListView, internal::Key};
    let extent = Signal::new(Constraints::tight(Size::new(120., 20.)));
    let row = ConstrainedBox::bound(&extent, ColoredBox::empty(Color::BLACK));
    let sibling = Widget::box_(Size::new(120., 20.), Color::WHITE).with_key("next");
    let list = ListView::new([row, sibling]);
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, list).into()).unwrap();
    frame(&mut runtime);
    let next = runtime.tree().element_with_key(&Key::from("next")).unwrap();
    for height in [20., 32., 10., 28.] {
        extent.set(Constraints::tight(Size::new(120., height)));
        frame(&mut runtime);
        let position = runtime.tree().element_bounds(next).unwrap();
        assert_eq!(position.origin.y, height);
        assert_eq!(position.size.height, 20.);
    }
}

#[test]
fn independent_windows_keep_their_last_published_values_until_their_own_frame() {
    let offset = Signal::new(Offset::ZERO);
    let fill = Signal::new(Color::WHITE);
    let content = Semantics::new(ColoredBox::bound(&fill)).label("patch");
    let shared: Widget = Center::new(Transform::bound_translation(
        &offset,
        SizedBox::square(20.).child(content),
    ))
    .into();
    let mut first = Runtime::new(shared.clone()).unwrap();
    let mut second = Runtime::new(shared).unwrap();
    frame(&mut first);
    frame(&mut second);
    let old = bounds(&second).unwrap();
    let key = Offset::new(51., 31.);
    let hit = second.tree().hit_test(key).unwrap();
    offset.set(Offset::new(10., 0.));
    fill.set(Color::BLACK);
    assert_eq!(self::fill(&frame(&mut first)), Some(Color::BLACK));
    assert_ne!(bounds(&first).unwrap(), old);
    assert_eq!(bounds(&second), Some(old));
    assert_eq!(second.tree().hit_test(key), Some(hit));
    assert!(second.frame_requested());
    assert_eq!(self::fill(&frame(&mut second)), Some(Color::BLACK));
    assert_eq!(bounds(&second), bounds(&first));
    assert_ne!(second.tree().hit_test(key), Some(hit));
}

#[test]
fn bound_width_stays_local_but_height_repositions_hit_and_semantics() {
    use incular_widgets::{
        RenderBox, RenderBoxChildren, RenderObjectWidget, SingleChildRenderObjectWidget,
    };

    #[derive(Clone)]
    struct HeightReader(Rc<Cell<usize>>);
    impl RenderObjectWidget for HeightReader {
        type RenderObject = Self;
        fn create_render_object(&self) -> Self {
            self.clone()
        }
    }
    impl RenderBox for HeightReader {
        fn perform_layout(&mut self, c: Constraints, kids: &mut RenderBoxChildren<'_>) -> Size {
            self.0.set(self.0.get() + 1);
            kids.layout_child_only(0, c.loosen()).unwrap();
            let shift = kids.child_height(0).unwrap();
            kids.position_child(0, Offset::new(shift, 0.));
            c.biggest()
        }
    }
    let layouts = Rc::new(Cell::new(0));
    let size = Signal::new(Constraints::tight(Size::new(10., 15.)));
    let child = ConstrainedBox::bound(&size, patch());
    let mut r = Runtime::new(
        SingleChildRenderObjectWidget::new(HeightReader(layouts.clone()), Some(child)).into(),
    )
    .unwrap();
    frame(&mut r);
    let before = layouts.get();
    let target = r.tree().hit_test(Offset::new(16., 2.)).unwrap();
    for (w, h, expected) in [
        (30., 15., before),
        (30., 35., before + 1),
        (20., 35., before + 1),
    ] {
        size.set(Constraints::tight(Size::new(w, h)));
        frame(&mut r);
        assert_eq!(layouts.get(), expected);
        assert_eq!(
            bounds(&r),
            Some(Rect::from_origin_size(Offset::new(h, 0.), Size::new(w, h)))
        );
        assert_eq!(r.tree().hit_test(Offset::new(h + w - 1., 2.)), Some(target));
        assert_ne!(r.tree().hit_test(Offset::new(h - 1., 2.)), Some(target));
    }
}
