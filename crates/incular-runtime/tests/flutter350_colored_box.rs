use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{Center, ColoredBox, CustomPaint, CustomPainter, SizedBox, Widget};

const FILL: Color = Color::rgba(0xab, 0xcd, 0xef, 255);
const CHILD: Color = Color::rgba(0x13, 0x25, 0x37, 255);
const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const AREA: Rect = Rect {
    origin: Offset::ZERO,
    size: VIEW,
};

fn frame(runtime: &mut Runtime, size: Size) -> DisplayList {
    runtime.run_frame(Constraints::tight(size)).unwrap().0
}

fn rectangles(picture: &DisplayList) -> Vec<(Rect, Color, bool)> {
    picture
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match *command {
            PaintCommand::Rect { rect, color } => Some((rect, color, true)),
            PaintCommand::HardEdgeRect { rect, color } => Some((rect, color, false)),
            _ => None,
        })
        .collect()
}

#[derive(Clone)]
struct TracePaint(Rc<RefCell<Vec<Size>>>);

impl CustomPainter for TracePaint {
    fn paint(&self, size: Size) -> DisplayList {
        self.0.borrow_mut().push(size);
        DisplayList::new()
    }

    fn should_repaint(&self, _old: &Self) -> bool {
        false
    }
}

#[test]
fn zero_size_childless_color_does_not_emit_a_fill_or_a_synthetic_child() {
    let pane = Widget::from(SizedBox::shrink().child(ColoredBox::empty(FILL)));
    let mut runtime = Runtime::new(pane).unwrap();
    assert!(rectangles(&frame(&mut runtime, Size::ZERO)).is_empty());
    let tree = runtime.tree();
    let colored = tree.children(tree.root().unwrap()).unwrap()[0];
    assert!(tree.children(colored).unwrap().is_empty());
    assert_eq!(tree.element_bounds(colored).unwrap().size, Size::ZERO);
}

#[test]
fn zero_size_skips_the_background_but_still_paints_the_child() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let child = CustomPaint::from_painter(Size::ZERO, TracePaint(calls.clone()));
    let colored = ColoredBox::new(FILL, child);
    let mut runtime = Runtime::new(SizedBox::shrink().child(colored).into()).unwrap();
    assert!(rectangles(&frame(&mut runtime, Size::ZERO)).is_empty());
    assert_eq!(calls.borrow().as_slice(), [Size::ZERO]);
}

#[test]
fn positive_childless_color_paints_exactly_one_rectangle() {
    let mut runtime = Runtime::new(ColoredBox::empty(FILL).into()).unwrap();
    assert_eq!(rectangles(&frame(&mut runtime, VIEW)), [(AREA, FILL, true)]);
    let tree = runtime.tree();
    assert!(tree.children(tree.root().unwrap()).unwrap().is_empty());
}

#[test]
fn positive_color_paints_under_its_child_at_the_same_origin() {
    let colored = ColoredBox::new(FILL, Widget::box_(Size::ZERO, CHILD));
    let mut runtime = Runtime::new(colored.into()).unwrap();
    assert_eq!(
        rectangles(&frame(&mut runtime, VIEW)),
        [(AREA, FILL, true), (AREA, CHILD, true)]
    );
}

#[test]
fn color_diagnostics_and_anti_alias_default_match_the_descriptor() {
    let colored = ColoredBox::empty(FILL);
    let debug = format!("{colored:?}");
    assert!(debug.contains(&format!("color: {FILL:?}")));
    assert!(debug.contains("is_anti_alias: true"));
    let built = ColoredBox::builder().color(FILL).build();
    assert_eq!(colored, built);
    let lowered = Widget::from(colored);
    assert_eq!(lowered.debug_type_name(), "ColoredBox");
}

#[test]
fn retained_switch_to_hard_edges_updates_paint_and_keeps_geometry() {
    let mut runtime = Runtime::new(ColoredBox::empty(FILL).into()).unwrap();
    let original = runtime.tree().root().unwrap();
    assert_eq!(rectangles(&frame(&mut runtime, VIEW)), [(AREA, FILL, true)]);
    let layouts = runtime.tree().diagnostics().layouts;
    runtime
        .schedule_update(
            original,
            ColoredBox::empty(FILL).is_anti_alias(false).into(),
        )
        .unwrap();
    assert_eq!(
        rectangles(&frame(&mut runtime, VIEW)),
        [(AREA, FILL, false)]
    );
    assert_eq!(runtime.tree().root(), Some(original));
    assert_eq!(runtime.tree().element_bounds(original).unwrap().size, VIEW);
    assert_eq!(runtime.tree().diagnostics().layouts, layouts);
}

#[test]
fn centered_color_box_does_not_crash_in_a_zero_area_view() {
    use incular_widgets::Placeholder;
    let view = Center::new(ColoredBox::new(FILL, Placeholder::new()));
    let mut runtime = Runtime::new(view.into()).unwrap();
    let _ = frame(&mut runtime, Size::ZERO);
    let tree = runtime.tree();
    let color = tree.children(tree.root().unwrap()).unwrap()[0];
    assert_eq!(tree.element_bounds(color).unwrap().size, Size::ZERO);
}

#[test]
fn transparent_color_still_emits_its_fill_with_no_border() {
    let mut runtime = Runtime::new(ColoredBox::empty(Color::TRANSPARENT).into()).unwrap();
    let list = frame(&mut runtime, VIEW);
    assert_eq!(rectangles(&list), [(AREA, Color::TRANSPARENT, true)]);
    assert!(
        !list
            .expanded()
            .commands()
            .iter()
            .any(|cmd| matches!(cmd, PaintCommand::Border { .. }))
    );
}

#[test]
fn an_empty_transparent_color_box_claims_only_its_half_open_bounds() {
    let mut runtime = Runtime::new(ColoredBox::empty(Color::TRANSPARENT).into()).unwrap();
    frame(&mut runtime, VIEW);
    let tree = runtime.tree();
    let render = tree.render_id(tree.root().unwrap()).unwrap();
    for hit in [Offset::ZERO, Offset::new(799.5, 599.5)] {
        assert_eq!(tree.hit_test(hit), Some(render));
    }
    for miss in [
        Offset::new(800., 1.),
        Offset::new(1., 600.),
        Offset::new(-1., 0.),
    ] {
        assert!(tree.hit_test(miss).is_none());
    }
}

#[test]
fn bound_fill_paints_the_same_frames_as_a_builder_without_rebuilding_or_relaying_out() {
    use incular_runtime::Signal;
    use incular_widgets::Semantics;
    use std::cell::Cell;

    for direct in [false, true] {
        let fill = Signal::new(FILL);
        let builds = Rc::new(Cell::new(0));
        let mut runtime = Runtime::new(ColoredBox::empty(FILL).into()).unwrap();
        let root = runtime.tree().root().unwrap();
        runtime
            .register_builder(root, {
                let fill = fill.clone();
                let builds = builds.clone();
                move || {
                    builds.set(builds.get() + 1);
                    let background = if direct {
                        ColoredBox::bound(&fill)
                    } else {
                        ColoredBox::empty(fill.get())
                    };
                    background
                        .is_anti_alias(false)
                        .child(Semantics::new(Widget::box_(VIEW, CHILD)).label("stable"))
                        .into()
                }
            })
            .unwrap();
        let expected = |color| [(AREA, color, false), (AREA, CHILD, true)];
        assert_eq!(rectangles(&frame(&mut runtime, VIEW)), expected(FILL));
        let child = runtime.tree().children(root).unwrap()[0];
        let hit = runtime.tree().hit_test(Offset::ZERO).unwrap();
        let semantic_id = |runtime: &Runtime| {
            runtime
                .tree()
                .semantics()
                .iter()
                .find(|(_, node)| node.label.as_deref() == Some("stable"))
                .unwrap()
                .0
        };
        let id = semantic_id(&runtime);
        let before = runtime.tree().diagnostics();
        let initial = builds.get();
        assert_eq!(fill.dependent_count(), 1);
        for n in 0..32 {
            assert!(!runtime.frame_requested());
            assert!(fill.set(Color::BLACK));
            let next = if n % 2 == 0 { Color::TRANSPARENT } else { FILL };
            assert!(fill.set(next));
            assert!(runtime.frame_requested());
            assert_eq!(rectangles(&frame(&mut runtime, VIEW)), expected(next));
            assert_eq!(runtime.tree().children(root).unwrap(), [child]);
            assert_eq!(runtime.tree().hit_test(Offset::ZERO), Some(hit));
            assert_eq!(semantic_id(&runtime), id);
            assert!(!fill.set(next));
            assert!(!runtime.frame_requested());
        }
        assert_eq!(builds.get() - initial, if direct { 0 } else { 32 });
        if direct {
            let after = runtime.tree().diagnostics();
            assert_eq!(after.layouts, before.layouts);
            assert_eq!(after.rebuilds, before.rebuilds);
            assert_eq!(after.paints - before.paints, 32);
        }
    }
}

#[test]
fn equal_color_rebind_is_not_elided_and_fixed_or_unmounted_fills_stop_listening() {
    use incular_runtime::Signal;
    let first = Signal::new(FILL);
    let second = Signal::new(FILL);
    let mut runtime =
        Runtime::new(SizedBox::expand().child(ColoredBox::bound(&first)).into()).unwrap();
    let parent = runtime.tree().root().unwrap();
    let root = runtime.tree().children(parent).unwrap()[0];
    frame(&mut runtime, VIEW);
    assert_eq!(first.dependent_count(), 1);
    runtime
        .schedule_update(root, ColoredBox::bound(second.clone()).into())
        .unwrap();
    assert_eq!(rectangles(&frame(&mut runtime, VIEW)), [(AREA, FILL, true)]);
    assert_eq!((first.dependent_count(), second.dependent_count()), (0, 1));
    first.set(Color::WHITE);
    assert!(!runtime.frame_requested());
    second.set(Color::TRANSPARENT);
    assert_eq!(
        rectangles(&frame(&mut runtime, VIEW)),
        [(AREA, Color::TRANSPARENT, true)]
    );
    assert_eq!(
        runtime.tree().hit_test(Offset::ZERO),
        runtime.tree().render_id(root)
    );
    runtime
        .schedule_update(root, ColoredBox::bound(&second).color(CHILD).into())
        .unwrap();
    assert_eq!(
        rectangles(&frame(&mut runtime, VIEW)),
        [(AREA, CHILD, true)]
    );
    assert_eq!(second.dependent_count(), 0);
    runtime
        .schedule_update(root, ColoredBox::bound(&first).into())
        .unwrap();
    assert_eq!(
        rectangles(&frame(&mut runtime, VIEW)),
        [(AREA, Color::WHITE, true)]
    );
    assert_eq!(first.dependent_count(), 1);
    runtime
        .schedule_update(parent, SizedBox::expand().into())
        .unwrap();
    frame(&mut runtime, VIEW);
    assert_eq!(first.dependent_count(), 0);
}

#[test]
fn a_shared_binding_keeps_each_window_awake_and_reads_the_latest_color_after_resize() {
    use incular_runtime::Signal;
    let fill = Signal::new(FILL);
    let mut first = Runtime::new(ColoredBox::bound(&fill).into()).unwrap();
    let mut other = Runtime::new(ColoredBox::bound(&fill).into()).unwrap();
    frame(&mut first, VIEW);
    assert!(rectangles(&frame(&mut other, Size::ZERO)).is_empty());
    assert_eq!(fill.dependent_count(), 2);
    fill.set(CHILD);
    assert_eq!(rectangles(&frame(&mut first, VIEW)), [(AREA, CHILD, true)]);
    assert!(!first.frame_requested());
    assert!(other.frame_requested());
    assert!(rectangles(&frame(&mut other, Size::ZERO)).is_empty());
    assert_eq!(rectangles(&frame(&mut other, VIEW)), [(AREA, CHILD, true)]);
    drop(other);
    assert_eq!(fill.dependent_count(), 1);
    drop(first);
    assert_eq!(fill.dependent_count(), 0);
}
