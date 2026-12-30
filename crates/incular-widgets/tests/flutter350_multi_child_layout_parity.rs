//! Flutter 3.50.0 CustomMultiChildLayout delegate and child contracts.
use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    Center, CustomMultiChildLayout, LayoutChildError, LayoutId, LayoutRelayout,
    MultiChildLayoutContext, MultiChildLayoutDelegate, SizedBox, Widget,
    internal::{Key, TreeError, WidgetTree},
};
use std::{cell::RefCell, panic::AssertUnwindSafe, rc::Rc};

const PARENT: Size = Size {
    width: 200.,
    height: 300.,
};
const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

#[derive(Clone, Copy)]
enum Mode {
    Regular,
    Duplicate,
}
#[derive(Default)]
struct Observations {
    constraints: Vec<Constraints>,
    laid_out: Vec<(u32, Size, Vec<Size>, bool)>,
    asked: Vec<(u32, u32)>,
}
struct Delegate {
    id: u32,
    relayout: bool,
    mode: Mode,
    log: Rc<RefCell<Observations>>,
}
impl MultiChildLayoutDelegate for Delegate {
    fn get_size(&self, constraints: Constraints) -> Size {
        self.log.borrow_mut().constraints.push(constraints);
        PARENT
    }
    fn perform_layout(&self, size: Size, ctx: &mut MultiChildLayoutContext<'_>) {
        let bounds = Constraints::loose(size);
        let a = ctx.layout_child(0usize, bounds);
        let b = match self.mode {
            Mode::Regular => ctx.layout_child(1usize, bounds),
            Mode::Duplicate => ctx.layout_child(0usize, Constraints::tight(Size::new(100., 90.))),
        };
        self.log
            .borrow_mut()
            .laid_out
            .push((self.id, size, vec![a, b], ctx.has_child("fred")));
    }
    fn should_relayout(&self, old: &Self) -> bool {
        self.log.borrow_mut().asked.push((self.id, old.id));
        self.relayout
    }
}

fn scene(
    log: &Rc<RefCell<Observations>>,
    id: u32,
    relayout: bool,
    count: usize,
    mode: Mode,
) -> Widget {
    let children = (0..count).map(|i| {
        let (width, height) = if i == 0 { (150., 100.) } else { (100., 200.) };
        Widget::from(LayoutId::new(
            i,
            SizedBox::new().width(width).height(height),
        ))
        .with_key(Key::Value(i as u64))
    });
    Center::new(CustomMultiChildLayout::new(
        Delegate {
            id,
            relayout,
            mode,
            log: log.clone(),
        },
        children,
    ))
    .into()
}

#[test]
fn delegate_and_child_constraints_match_exact_control() {
    let log = Rc::new(RefCell::new(Observations::default()));
    let mut tree = WidgetTree::new();
    tree.mount(scene(&log, 0, false, 2, Mode::Regular)).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let view = log.borrow();
    assert_eq!(view.constraints.last(), Some(&Constraints::loose(VIEW)));
    assert_eq!(
        view.laid_out.last(),
        Some(&(
            0,
            PARENT,
            vec![Size::new(150., 100.), Size::new(100., 200.)],
            false
        ))
    );
}

#[test]
fn the_replacement_delegate_decides_if_layout_runs() {
    let log = Rc::new(RefCell::new(Observations::default()));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(&log, 1, false, 2, Mode::Regular)).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert!(log.borrow().asked.is_empty());
    assert!(log.borrow().laid_out.iter().any(|(id, ..)| *id == 1));
    for (id, needs_layout) in [(2, false), (3, true)] {
        tree.update(root, scene(&log, id, needs_layout, 2, Mode::Regular))
            .unwrap();
        tree.layout(Constraints::tight(VIEW)).unwrap();
    }
    let facts = log.borrow();
    let observed = [(2, 1), (3, 2)].map(|(new, old)| {
        (
            facts.asked.contains(&(new, old)),
            facts.laid_out.iter().any(|(id, ..)| *id == new),
        )
    });
    assert_eq!(
        observed,
        [(true, false), (true, true)],
        "all receivers: {:?}",
        facts.asked
    );
}

fn layout_with_invalid_slots(count: usize, mode: Mode) -> WidgetTree {
    let log = Rc::new(RefCell::new(Observations::default()));
    let mut tree = WidgetTree::new();
    tree.mount(scene(&log, 1, false, count, mode)).unwrap();
    tree
}

#[test]
fn child_cannot_be_laid_out_twice() {
    let mut tree = layout_with_invalid_slots(1, Mode::Duplicate);
    let failure =
        std::panic::catch_unwind(AssertUnwindSafe(|| tree.layout(Constraints::tight(VIEW))))
            .expect_err("infallible layout_child must reject a duplicate");
    let message = failure.downcast_ref::<String>().unwrap();
    assert!(
        message.contains("AlreadyLaidOut") && message.contains("0"),
        "{message}"
    );
}

fn check_missing_layout(count: usize, expected: usize) {
    let mut tree = layout_with_invalid_slots(count, Mode::Regular);
    assert!(matches!(
        tree.layout(Constraints::tight(VIEW)).map_err(TreeError::into_cause),
        Err(TreeError::InvalidWidgetConfiguration { widget: "CustomMultiChildLayout", reason })
            if reason.starts_with(&format!("delegate did not lay out {expected} child slot(s)"))
    ));
}

#[test]
fn forgetting_one_child_rejects_layout() {
    check_missing_layout(3, 1);
}
#[test]
fn forgetting_two_children_rejects_layout() {
    check_missing_layout(4, 2);
}

struct FallibleDuplicate;
impl MultiChildLayoutDelegate for FallibleDuplicate {
    fn should_relayout(&self, _: &Self) -> bool {
        false
    }

    fn perform_layout(&self, _: Size, ctx: &mut MultiChildLayoutContext<'_>) {
        assert!(!ctx.has_child("unknown"));
        let first = ctx
            .try_layout_child("child", Constraints::tight(Size::new(70., 40.)))
            .unwrap();
        assert_eq!(first, Size::new(70., 40.));
        assert_eq!(
            ctx.try_layout_child("child", Constraints::tight(Size::new(10., 10.))),
            Err(LayoutChildError::AlreadyLaidOut("child".into())),
        );
    }
}

#[test]
fn rejected_second_measurement_preserves_the_first_size() {
    let child = Widget::from(LayoutId::new("child", SizedBox::new())).with_key(Key::Value(70));
    let mut tree = WidgetTree::new();
    tree.mount(CustomMultiChildLayout::new(FallibleDuplicate, [child]).into())
        .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let key = tree.element_with_key(&Key::Value(70)).unwrap();
    assert_eq!(tree.element_bounds(key).unwrap().size, Size::new(70., 40.));
}

struct Pref(Rc<std::cell::Cell<Size>>, Option<LayoutRelayout>);
impl MultiChildLayoutDelegate for Pref {
    fn relayout(&self) -> Option<LayoutRelayout> {
        self.1.clone()
    }
    fn get_size(&self, _: Constraints) -> Size {
        self.0.get()
    }
    fn perform_layout(&self, _: Size, _: &mut MultiChildLayoutContext<'_>) {}
    fn should_relayout(&self, old: &Self) -> bool {
        self.0.get() != old.0.get()
    }
}
fn preferred(size: Rc<std::cell::Cell<Size>>) -> Widget {
    preferred_with_signal(size, None)
}

fn preferred_with_signal(
    size: Rc<std::cell::Cell<Size>>,
    signal: Option<LayoutRelayout>,
) -> Widget {
    Center::new(
        Widget::from(CustomMultiChildLayout::new(
            Pref(size, signal),
            Vec::<Widget>::new(),
        ))
        .with_key(Key::Value(50)),
    )
    .into()
}
fn preferred_size(tree: &WidgetTree) -> Size {
    let id = tree.element_with_key(&Key::Value(50)).unwrap();
    tree.element_bounds(id).unwrap().size
}

#[test]
fn preferred_size_can_change_under_loose_constraints() {
    use std::cell::Cell;
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(preferred(Rc::new(Cell::new(Size::new(300., 200.)))))
        .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(preferred_size(&tree), Size::new(300., 200.));
    tree.update(root, preferred(Rc::new(Cell::new(Size::new(350., 250.)))))
        .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(preferred_size(&tree), Size::new(350., 250.));
}

#[test]
fn existing_delegate_can_trigger_relayout_without_replacement() {
    use std::cell::Cell;
    let mut tree = WidgetTree::new();
    let state = Rc::new(Cell::new(Size::new(100., 200.)));
    let signal = LayoutRelayout::default();
    let root = tree
        .mount(preferred_with_signal(state.clone(), Some(signal.clone())))
        .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(preferred_size(&tree), Size::new(100., 200.));
    state.set(Size::new(150., 240.));
    signal.notify();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let observed = preferred_size(&tree);
    // Preserve the state-before-change observation for the replacement's
    // delegate diff, then install a genuinely new preferred size.
    state.set(Size::new(100., 200.));
    tree.update(root, preferred(Rc::new(Cell::new(Size::new(150., 240.)))))
        .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(
        preferred_size(&tree),
        Size::new(150., 240.),
        "new delegate control"
    );
    assert_eq!(
        observed,
        Size::new(150., 240.),
        "same retained delegate relayout"
    );
}

#[test]
fn nested_multichild_layout_has_independent_slots_with_same_ids() {
    let log = Rc::new(RefCell::new(Observations::default()));
    let layout = |id| Delegate {
        id,
        relayout: false,
        mode: Mode::Regular,
        log: log.clone(),
    };
    let inner = CustomMultiChildLayout::new(
        layout(1),
        [
            LayoutId::new(0usize, SizedBox::new().width(150.).height(100.)),
            LayoutId::new(1usize, SizedBox::new().width(100.).height(200.)),
        ],
    );
    let outer = Center::new(CustomMultiChildLayout::new(
        layout(2),
        [
            LayoutId::new(0usize, inner),
            LayoutId::new(1usize, SizedBox::new().width(100.).height(200.)),
        ],
    ));
    let mut tree = WidgetTree::new();
    tree.mount(outer.into()).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let log = log.borrow();
    assert!(log.laid_out.iter().any(|(id, ..)| *id == 1));
    assert_eq!(
        log.laid_out.last(),
        Some(&(2, PARENT, vec![PARENT, Size::new(100., 200.)], false))
    );
}

#[test]
fn zero_size_parent_clamps_even_nonzero_preferred_geometry() {
    let mut tree = WidgetTree::new();
    tree.mount(preferred(Rc::new(std::cell::Cell::new(Size::new(
        100., 200.,
    )))))
    .unwrap();
    tree.layout(Constraints::tight(Size::ZERO)).unwrap();
    let _ = tree.paint();
    assert_eq!(preferred_size(&tree), Size::ZERO);
}

#[derive(Clone, Copy)]
enum IdCheck {
    Layout,
    Position,
    BadConstraints,
}
struct IdProbe(IdCheck);
impl MultiChildLayoutDelegate for IdProbe {
    fn get_size(&self, _: Constraints) -> Size {
        PARENT
    }
    fn should_relayout(&self, _: &Self) -> bool {
        true
    }
    fn perform_layout(&self, size: Size, ctx: &mut MultiChildLayoutContext<'_>) {
        match self.0 {
            IdCheck::Layout => {
                ctx.layout_child(0usize, Constraints::loose(size));
                ctx.layout_child(1usize, Constraints::loose(size));
            }
            IdCheck::Position => {
                ctx.position_child(0usize, incular_core::Offset::ZERO);
                ctx.position_child(1usize, incular_core::Offset::ZERO);
            }
            IdCheck::BadConstraints => {
                ctx.layout_child(0usize, Constraints::new(0., -1., 0., -1.));
            }
        }
    }
}

fn id_scene(tree: &mut WidgetTree, case: IdCheck) {
    let child = Widget::from(LayoutId::new(
        0usize,
        SizedBox::new().width(100.).height(100.),
    ))
    .with_key(Key::Value(77));
    tree.mount(Center::new(CustomMultiChildLayout::new(IdProbe(case), [child])).into())
        .unwrap();
}

fn missing_id(case: IdCheck) {
    let mut tree = WidgetTree::new();
    id_scene(&mut tree, case);
    let panic =
        std::panic::catch_unwind(AssertUnwindSafe(|| tree.layout(Constraints::tight(VIEW))))
            .expect_err("nonexistent id must be rejected");
    let error = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap();
    assert!(
        error.contains("MissingLayoutChild") && error.contains("1"),
        "{error}"
    );
}

#[test]
fn cannot_layout_a_missing_id() {
    missing_id(IdCheck::Layout);
}
#[test]
fn cannot_position_a_missing_id() {
    missing_id(IdCheck::Position);
}

#[test]
fn negative_child_maximum_is_not_silently_accepted() {
    let mut tree = WidgetTree::new();
    id_scene(&mut tree, IdCheck::BadConstraints);
    let result =
        std::panic::catch_unwind(AssertUnwindSafe(|| tree.layout(Constraints::tight(VIEW))));
    if matches!(result, Ok(Ok(_))) {
        let id = tree.element_with_key(&Key::Value(77)).unwrap();
        panic!(
            "negative maxima were accepted and laid out as {:?}",
            tree.element_bounds(id).unwrap().size
        );
    }
}

#[test]
fn a_child_without_any_layout_id_is_rejected() {
    let mut tree = WidgetTree::new();
    let child = Widget::from(SizedBox::new().width(100.)).with_key(Key::Value(90));
    let pref = Pref(Rc::new(std::cell::Cell::new(Size::new(10., 10.))), None);
    tree.mount(Center::new(CustomMultiChildLayout::new(pref, [child])).into())
        .unwrap();
    assert!(matches!(
        tree.layout(Constraints::tight(VIEW)).map_err(TreeError::into_cause),
        Err(TreeError::InvalidWidgetConfiguration { widget: "CustomMultiChildLayout", reason })
            if reason == "child at position 0 has no LayoutId"
    ));
}

#[test]
fn one_delegate_reenters_for_nested_layouts_without_replacing_the_outer_slots() {
    let log = Rc::new(RefCell::new(Observations::default()));
    let delegate = Rc::new(Delegate {
        id: 42,
        relayout: false,
        mode: Mode::Regular,
        log: log.clone(),
    });
    let fixed = |name, width, height| {
        Widget::from(SizedBox::new().width(width).height(height)).with_key(name)
    };
    let inner = Widget::from(CustomMultiChildLayout::with_shared_delegate(
        delegate.clone(),
        [
            LayoutId::new(0usize, fixed("inner zero", 150., 100.)),
            LayoutId::new(1usize, fixed("inner one", 100., 200.)),
        ],
    ))
    .with_key("nested layout");
    let outer = Widget::from(CustomMultiChildLayout::with_shared_delegate(
        delegate.clone(),
        [
            LayoutId::new(0usize, inner),
            LayoutId::new(1usize, fixed("outer one", 100., 200.)),
        ],
    ))
    .with_key("outer layout");
    let descriptor: Widget = Center::new(outer).into();

    let mut tree = WidgetTree::new();
    let root = tree.mount(descriptor.clone()).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let observed = log.borrow();
    assert_eq!(
        observed.constraints,
        [Constraints::loose(VIEW), Constraints::loose(PARENT)]
    );
    assert_eq!(
        observed.laid_out,
        [
            (
                42,
                PARENT,
                vec![Size::new(150., 100.), Size::new(100., 200.)],
                false
            ),
            (42, PARENT, vec![PARENT, Size::new(100., 200.)], false),
        ]
    );
    assert!(observed.asked.is_empty());
    drop(observed);
    let size = |name: &str| {
        let element = tree.element_with_key(&Key::from(name)).unwrap();
        tree.element_layout_size(element).unwrap()
    };
    assert_eq!(size("nested layout"), PARENT);
    assert_eq!(size("outer layout"), PARENT);
    assert_eq!(size("inner zero"), Size::new(150., 100.));
    assert_eq!(size("inner one"), Size::new(100., 200.));
    assert_eq!(size("outer one"), Size::new(100., 200.));

    tree.update(root, descriptor).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(log.borrow().laid_out.len(), 2);
    assert!(log.borrow().asked.is_empty());
    tree.verify_invariants().unwrap();
}

struct RecoverableLayout(IdCheck);

impl MultiChildLayoutDelegate for RecoverableLayout {
    fn get_size(&self, _: Constraints) -> Size {
        PARENT
    }

    fn should_relayout(&self, _: &Self) -> bool {
        true
    }

    fn perform_layout(&self, _: Size, ctx: &mut MultiChildLayoutContext<'_>) {
        use incular_core::Offset;
        use incular_widgets::MissingLayoutChild;

        let bounds = Constraints::tight(Size::new(73., 42.));
        assert!(ctx.has_child(0usize));
        assert!(!ctx.has_child(1usize));
        match self.0 {
            IdCheck::Layout => assert_eq!(
                ctx.try_layout_child(1usize, bounds),
                Err(LayoutChildError::Missing(MissingLayoutChild(1usize.into())))
            ),
            IdCheck::Position => assert_eq!(
                ctx.try_position_child(1usize, Offset::new(711., -349.)),
                Err(MissingLayoutChild(1usize.into()))
            ),
            IdCheck::BadConstraints => {
                assert_eq!(
                    Constraints::try_new(-1., -2., -3., -4.),
                    Err(incular_config::ConstraintError::Invalid)
                );
            }
        }
        assert_eq!(
            ctx.try_layout_child(0usize, bounds),
            Ok(Size::new(73., 42.))
        );
        ctx.try_position_child(0usize, Offset::new(13., 19.))
            .unwrap();
    }
}

#[test]
fn invalid_slot_and_constraint_requests_leave_the_real_child_unmodified() {
    use incular_core::{Offset, Rect};

    for case in [IdCheck::Layout, IdCheck::Position, IdCheck::BadConstraints] {
        let child =
            Widget::from(LayoutId::new(0usize, SizedBox::square(1.))).with_key("valid child");
        let mut tree = WidgetTree::new();
        tree.mount(
            Center::new(CustomMultiChildLayout::new(
                RecoverableLayout(case),
                [child],
            ))
            .into(),
        )
        .unwrap();
        tree.layout(Constraints::tight(VIEW)).unwrap();
        let child = tree.element_with_key(&"valid child".into()).unwrap();
        assert_eq!(
            tree.element_bounds(child),
            Some(Rect::from_origin_size(
                Offset::new(313., 169.),
                Size::new(73., 42.)
            ))
        );
        tree.verify_invariants().unwrap();
    }
}

struct RelayoutAfterError {
    stage: Rc<std::cell::Cell<u8>>,
    relayout: LayoutRelayout,
}

impl MultiChildLayoutDelegate for RelayoutAfterError {
    fn relayout(&self) -> Option<LayoutRelayout> {
        Some(self.relayout.clone())
    }

    fn get_size(&self, _: Constraints) -> Size {
        PARENT
    }

    fn should_relayout(&self, _: &Self) -> bool {
        false
    }

    fn perform_layout(&self, _: Size, ctx: &mut MultiChildLayoutContext<'_>) {
        use incular_core::Offset;

        match self.stage.get() {
            0 => {
                ctx.layout_child(0usize, Constraints::tight(Size::new(100., 40.)));
                ctx.position_child(0usize, Offset::new(5., 7.));
            }
            1 => {
                ctx.layout_child(0usize, Constraints::tight(Size::new(135., 55.)));
                ctx.position_child(1usize, Offset::new(77., 93.));
            }
            2 => {
                ctx.layout_child(0usize, Constraints::tight(Size::new(73., 42.)));
                ctx.position_child(0usize, Offset::new(13., 19.));
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn a_corrected_relayout_recovers_the_same_child_after_a_real_layout_failure() {
    use incular_core::{Color, Offset, Rect};
    use incular_rendering::PaintCommand;

    let stage = Rc::new(std::cell::Cell::new(0));
    let signal = LayoutRelayout::default();
    let child = Widget::from(LayoutId::new(
        0usize,
        Widget::box_(Size::new(1., 1.), Color::WHITE),
    ))
    .with_key("recovering child");
    let mut tree = WidgetTree::new();
    tree.mount(
        Center::new(CustomMultiChildLayout::new(
            RelayoutAfterError {
                stage: stage.clone(),
                relayout: signal.clone(),
            },
            [child],
        ))
        .into(),
    )
    .unwrap();
    let constraints = Constraints::tight(VIEW);
    tree.layout(constraints).unwrap();
    let _ = tree.paint();
    let child = tree.element_with_key(&"recovering child".into()).unwrap();
    let render = tree.render_id(child).unwrap();
    assert_eq!(
        tree.element_bounds(child),
        Some(Rect::from_origin_size(
            Offset::new(305., 157.),
            Size::new(100., 40.)
        ))
    );

    stage.set(1);
    signal.notify();
    let error = std::panic::catch_unwind(AssertUnwindSafe(|| tree.layout(constraints)))
        .expect_err("invalid position request must abort the layout pass");
    assert!(
        error
            .downcast_ref::<String>()
            .unwrap()
            .contains("MissingLayoutChild")
    );

    stage.set(2);
    signal.notify();
    tree.layout(constraints).unwrap();
    assert_eq!(
        tree.element_with_key(&"recovering child".into()),
        Some(child)
    );
    assert_eq!(tree.render_id(child), Some(render));
    assert_eq!(
        tree.element_bounds(child),
        Some(Rect::from_origin_size(
            Offset::new(313., 169.),
            Size::new(73., 42.)
        ))
    );
    assert!(tree.paint().expanded().commands().iter().any(|command| matches!(
        command, PaintCommand::Rect { rect, color } if rect.size == Size::new(73., 42.) && *color == Color::WHITE
    )));
    tree.verify_invariants().unwrap();
}
