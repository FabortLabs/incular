//! Flutter 3.50.0 CustomSingleChildLayout delegate input and relayout counterparts.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{Offset, Rect, Size};
use incular_widgets::{
    Center, CustomSingleChildLayout, Directionality, SingleChildLayoutDelegate, SizedBox,
    TextDirection, Widget,
    internal::{Key, WidgetTree},
};

const LAYOUT: u64 = 1;
const CHILD: u64 = 2;
const VIEWPORT: Size = Size {
    width: 800.,
    height: 600.,
};

#[derive(Default)]
struct Calls {
    size: Cell<Option<Constraints>>,
    constraints: Cell<Option<Constraints>>,
    position: Cell<Option<(Size, Size)>>,
    old_delegates: RefCell<Vec<u8>>,
}

struct RecordedDelegate {
    id: u8,
    calls: Rc<Calls>,
    relayout: bool,
}

impl SingleChildLayoutDelegate for RecordedDelegate {
    fn get_size(&self, constraints: Constraints) -> Size {
        self.calls.size.set(Some(constraints));
        Size::new(200., 300.)
    }

    fn get_constraints_for_child(&self, constraints: Constraints) -> Constraints {
        self.calls.constraints.set(Some(constraints));
        Constraints::new(100., 150., 200., 400.)
    }

    fn get_position_for_child(&self, size: Size, child: Size) -> Offset {
        self.calls.position.set(Some((size, child)));
        Offset::ZERO
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self.calls.old_delegates.borrow_mut().push(old.id);
        self.relayout
    }
}

struct FixedSize(Size);

impl SingleChildLayoutDelegate for FixedSize {
    fn get_size(&self, _: Constraints) -> Size {
        self.0
    }

    fn get_constraints_for_child(&self, _: Constraints) -> Constraints {
        Constraints::tight(self.0)
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self.0 != old.0
    }
}

fn centered(delegate: impl SingleChildLayoutDelegate) -> Widget {
    // For the finite child constraints in this fixture, a childless Flutter
    // Container occupies the largest size allowed by the delegate.
    let child = Widget::from(SizedBox::expand()).with_key(CHILD);
    Center::new(Widget::from(CustomSingleChildLayout::new(delegate, child)).with_key(LAYOUT)).into()
}

fn bounds(tree: &WidgetTree, key: u64) -> Rect {
    let element = tree.element_with_key(&Key::from(key)).expect("fixture key");
    tree.element_bounds(element).expect("fixture bounds")
}

// widgets/custom_single_child_layout_test.dart:100, "Control test for CustomSingleChildLayout".
#[test]
fn delegate_measures_against_outer_constraints_and_positions_with_actual_sizes() {
    let calls = Rc::new(Calls::default());
    let mut tree = WidgetTree::new();
    tree.mount(centered(RecordedDelegate {
        id: 1,
        calls: Rc::clone(&calls),
        relayout: false,
    }))
    .expect("mount");
    tree.layout(Constraints::tight(VIEWPORT)).expect("layout");
    let loose = Some(Constraints::loose(VIEWPORT));
    assert_eq!(calls.size.get(), loose);
    assert_eq!(calls.constraints.get(), loose);
    assert_eq!(
        calls.position.get(),
        Some((Size::new(200., 300.), Size::new(150., 400.)))
    );
    assert_eq!(bounds(&tree, CHILD).origin, bounds(&tree, LAYOUT).origin);
}

// widgets/custom_single_child_layout_test.dart:121, "Test SingleChildDelegate shouldRelayout method".
#[test]
fn replacing_delegate_only_requests_layout_when_new_delegate_agrees() {
    let frame = Constraints::tight(VIEWPORT);
    let (first, skip, relayout) = (
        Rc::new(Calls::default()),
        Rc::new(Calls::default()),
        Rc::new(Calls::default()),
    );
    let scene = |id, calls: &Rc<Calls>, relayout| {
        centered(RecordedDelegate {
            id,
            calls: Rc::clone(calls),
            relayout,
        })
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(1, &first, false)).expect("mount");
    tree.layout(frame).expect("initial");
    assert!(first.constraints.get().is_some());
    assert!(first.old_delegates.borrow().is_empty());

    tree.update(root, scene(2, &skip, false))
        .expect("replace without layout");
    tree.layout(frame).expect("second frame");
    let second = (
        skip.old_delegates.borrow().contains(&1),
        skip.constraints.get().is_some(),
    );

    tree.update(root, scene(3, &relayout, true))
        .expect("replace with relayout");
    tree.layout(frame).expect("third frame");
    let third = (
        !relayout.old_delegates.borrow().is_empty(),
        relayout.constraints.get().is_some(),
    );
    assert_eq!(
        (second, third),
        ((true, false), (true, true)),
        "(new delegate called, layout performed); initial delegate received comparison against {:?}",
        first.old_delegates.borrow()
    );
}

// widgets/custom_single_child_layout_test.dart:144, "Delegate can change size".
#[test]
fn changed_fixed_size_delegate_updates_parent_and_child_geometry() {
    let frame = Constraints::tight(VIEWPORT);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(centered(FixedSize(Size::new(100., 200.))))
        .expect("mount");
    tree.layout(frame).expect("first layout");
    for key in [LAYOUT, CHILD] {
        assert_eq!(bounds(&tree, key).size, Size::new(100., 200.));
    }
    tree.update(root, centered(FixedSize(Size::new(150., 240.))))
        .expect("replace delegate");
    tree.layout(frame).expect("second layout");
    for key in [LAYOUT, CHILD] {
        assert_eq!(bounds(&tree, key).size, Size::new(150., 240.));
    }
}

struct NotifiedSingle {
    size: Rc<std::cell::Cell<Size>>,
    signal: incular_widgets::LayoutRelayout,
    child_layouts: Rc<Cell<usize>>,
}

impl SingleChildLayoutDelegate for NotifiedSingle {
    fn get_size(&self, _: Constraints) -> Size {
        self.size.get()
    }

    fn get_constraints_for_child(&self, _: Constraints) -> Constraints {
        self.child_layouts.set(self.child_layouts.get() + 1);
        Constraints::tight(self.size.get())
    }

    fn relayout(&self) -> Option<incular_widgets::LayoutRelayout> {
        Some(self.signal.clone())
    }

    fn should_relayout(&self, _: &Self) -> bool {
        false
    }
}

#[test]
fn a_replacement_can_keep_geometry_but_switch_relayout_sources() {
    use incular_widgets::LayoutRelayout;
    use std::cell::Cell;
    let first = Rc::new(Cell::new(Size::new(100., 100.)));
    let second = Rc::new(Cell::new(Size::new(180., 140.)));
    let first_signal = LayoutRelayout::default();
    let second_signal = LayoutRelayout::default();
    let frame = |size, signal| {
        centered(NotifiedSingle {
            size,
            signal,
            child_layouts: Rc::new(Cell::new(0)),
        })
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(frame(first.clone(), first_signal.clone()))
        .unwrap();
    let constraints = Constraints::tight(VIEWPORT);
    tree.layout(constraints).unwrap();
    let initial = bounds(&tree, LAYOUT);
    assert_eq!(initial.size, Size::new(100., 100.));
    tree.update(root, frame(second.clone(), second_signal.clone()))
        .unwrap();
    tree.layout(constraints).unwrap();
    assert_eq!(bounds(&tree, LAYOUT), initial);
    first.set(Size::new(50., 50.));
    first_signal.notify();
    tree.layout(constraints).unwrap();
    assert_eq!(bounds(&tree, LAYOUT), initial);
    second.set(Size::new(200., 160.));
    second_signal.notify();
    tree.layout(constraints).unwrap();
    assert_eq!(bounds(&tree, LAYOUT).size, second.get());
}

// widgets/custom_single_child_layout_test.dart:156, "Can use listener for relayout".
#[test]
fn a_listener_updates_the_retained_delegate_and_sized_child_without_a_build() {
    use incular_widgets::{Builder, LayoutRelayout};

    let size = Rc::new(Cell::new(Size::new(100., 200.)));
    let signal = LayoutRelayout::default();
    let child_layouts = Rc::new(Cell::new(0));
    let builds = Rc::new(Cell::new(0));
    let scene = centered(NotifiedSingle {
        size: size.clone(),
        signal: signal.clone(),
        child_layouts: child_layouts.clone(),
    });
    let mut tree = WidgetTree::new();
    tree.mount(
        Builder::new({
            let builds = builds.clone();
            move |_| {
                builds.set(builds.get() + 1);
                scene.clone()
            }
        })
        .into(),
    )
    .unwrap();
    let constraints = Constraints::tight(VIEWPORT);
    tree.layout(constraints).unwrap();
    let owner = tree.element_with_key(&Key::from(LAYOUT)).unwrap();
    let render = tree.render_id(owner);
    for key in [LAYOUT, CHILD] {
        assert_eq!(bounds(&tree, key).size, Size::new(100., 200.));
    }
    assert_eq!(child_layouts.get(), 1);

    size.set(Size::new(150., 240.));
    signal.notify();
    tree.layout(constraints).unwrap();
    for key in [LAYOUT, CHILD] {
        assert_eq!(bounds(&tree, key).size, Size::new(150., 240.));
    }
    assert_eq!(tree.element_with_key(&Key::from(LAYOUT)), Some(owner));
    assert_eq!(tree.render_id(owner), render);
    assert_eq!(child_layouts.get(), 2);
    assert_eq!(builds.get(), 1);
    tree.layout(constraints).unwrap();
    assert_eq!(child_layouts.get(), 2);
}

// widgets/custom_single_child_layout_test.dart:172, "CustomSingleChildLayout does not crash at zero area".
#[test]
fn a_childless_notifier_delegate_constrains_to_zero_and_never_lays_out_a_child() {
    use incular_widgets::LayoutRelayout;

    let size = Rc::new(Cell::new(Size::new(100., 200.)));
    let signal = LayoutRelayout::default();
    let child_layouts = Rc::new(Cell::new(0));
    let layout = CustomSingleChildLayout::without_child(NotifiedSingle {
        size: size.clone(),
        signal: signal.clone(),
        child_layouts: child_layouts.clone(),
    });
    let scene = Directionality::new(
        TextDirection::Ltr,
        Center::new(Widget::from(layout).with_key(LAYOUT)),
    );
    let mut tree = WidgetTree::new();
    tree.mount(scene.into()).unwrap();
    tree.layout(Constraints::tight(Size::ZERO)).unwrap();
    let owner = tree.element_with_key(&Key::from(LAYOUT)).unwrap();
    assert_eq!(bounds(&tree, LAYOUT).size, Size::ZERO);
    assert!(tree.children(owner).unwrap_or_default().is_empty());
    assert_eq!(child_layouts.get(), 0);

    tree.layout(Constraints::tight(VIEWPORT)).unwrap();
    assert_eq!(bounds(&tree, LAYOUT).size, size.get());
    size.set(Size::new(150., 240.));
    signal.notify();
    tree.layout(Constraints::tight(VIEWPORT)).unwrap();
    assert_eq!(bounds(&tree, LAYOUT).size, size.get());
    assert_eq!(child_layouts.get(), 0);
}

#[test]
fn explicit_dry_delegate_sizes_without_calling_wet_layout_or_child_policy() {
    #[derive(Clone)]
    struct Probe {
        dry_allowed: bool,
        dry: Rc<Cell<u32>>,
        wet: Rc<Cell<u32>>,
        child: Rc<Cell<u32>>,
    }

    impl SingleChildLayoutDelegate for Probe {
        fn get_size(&self, _: Constraints) -> Size {
            self.wet.set(self.wet.get() + 1);
            Size::new(50., 40.)
        }

        fn get_dry_size(&self, _: Constraints) -> Option<Size> {
            self.dry.set(self.dry.get() + 1);
            self.dry_allowed.then(|| Size::new(50., 40.))
        }

        fn get_constraints_for_child(&self, bounds: Constraints) -> Constraints {
            self.child.set(self.child.get() + 1);
            bounds
        }

        fn should_relayout(&self, _: &Self) -> bool {
            true
        }
    }

    for allowed in [true, false] {
        let probe = Probe {
            dry_allowed: allowed,
            dry: Rc::default(),
            wet: Rc::default(),
            child: Rc::default(),
        };
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(CustomSingleChildLayout::new(probe.clone(), SizedBox::shrink()).into())
            .unwrap();
        let id = tree.render_id(root).unwrap();
        let bounds = Constraints::at_most(100., 100.);
        let capped = Constraints::at_most(32., 25.);
        assert_eq!(
            tree.dry_layout_size(id, bounds),
            allowed.then(|| Size::new(50., 40.))
        );
        assert_eq!(probe.dry.get(), 1);
        assert_eq!(probe.wet.get(), 0);
        assert_eq!(probe.child.get(), 0);
        assert_eq!(tree.element_layout_size(root), None);

        tree.layout(bounds).unwrap();
        assert_eq!(tree.element_layout_size(root), Some(Size::new(50., 40.)));
        assert_eq!(
            tree.dry_layout_size(id, capped),
            allowed.then(|| Size::new(32., 25.))
        );
        assert_eq!(probe.dry.get(), 2);
        assert_eq!(probe.wet.get(), 1);
        assert_eq!(probe.child.get(), 1);
        assert_eq!(tree.element_layout_size(root), Some(Size::new(50., 40.)));
    }
}

#[test]
fn custom_intrinsics_tighten_only_the_finite_cross_axis_and_skip_child_layout() {
    use incular_widgets::IntrinsicWidth;

    #[derive(Clone)]
    struct IntrinsicProbe {
        dry_bounds: Rc<RefCell<Vec<Constraints>>>,
        wet_sizes: Rc<Cell<usize>>,
        child_layouts: Rc<Cell<usize>>,
        opt_in: bool,
    }

    fn requested_size(bounds: Constraints) -> Size {
        let width = if bounds.is_height_bounded() {
            bounds.max_height() / 2.
        } else {
            50.
        };
        let height = if bounds.is_width_bounded() {
            bounds.max_width() / 4.
        } else {
            40.
        };
        Size::new(width, height)
    }

    impl SingleChildLayoutDelegate for IntrinsicProbe {
        fn get_size(&self, bounds: Constraints) -> Size {
            self.wet_sizes.set(self.wet_sizes.get() + 1);
            requested_size(bounds)
        }

        fn get_dry_size(&self, bounds: Constraints) -> Option<Size> {
            self.dry_bounds.borrow_mut().push(bounds);
            self.opt_in.then(|| requested_size(bounds))
        }

        fn get_constraints_for_child(&self, bounds: Constraints) -> Constraints {
            self.child_layouts.set(self.child_layouts.get() + 1);
            bounds
        }

        fn should_relayout(&self, _: &Self) -> bool {
            true
        }
    }

    let fixture = |opt_in| IntrinsicProbe {
        dry_bounds: Rc::default(),
        wet_sizes: Rc::default(),
        child_layouts: Rc::default(),
        opt_in,
    };
    let pure = fixture(true);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(CustomSingleChildLayout::new(pure.clone(), SizedBox::shrink()).into())
        .unwrap();
    let id = tree.render_id(root).unwrap();
    assert_eq!(tree.max_intrinsic_width(id, 60.), Some(30.));
    assert_eq!(tree.min_intrinsic_height(id, 120.), Some(30.));
    assert_eq!(tree.min_intrinsic_width(id, f32::INFINITY), Some(50.));
    assert_eq!(
        *pure.dry_bounds.borrow(),
        [
            Constraints::new(0., f32::INFINITY, 60., 60.),
            Constraints::new(120., 120., 0., f32::INFINITY),
            Constraints::unbounded(),
        ],
    );
    assert_eq!(pure.wet_sizes.get(), 0);
    assert_eq!(pure.child_layouts.get(), 0);

    for opt_in in [false, true] {
        let probe = fixture(opt_in);
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(
                IntrinsicWidth::new(CustomSingleChildLayout::new(
                    probe.clone(),
                    SizedBox::shrink(),
                ))
                .into(),
            )
            .unwrap();
        tree.layout(Constraints::at_most(100., 60.)).unwrap();
        assert_eq!(tree.element_layout_size(root), Some(Size::new(30., 7.5)));
        assert_eq!(probe.wet_sizes.get(), if opt_in { 1 } else { 2 });
        assert_eq!(probe.child_layouts.get(), 1);
    }
}
