//! Stateful child disposal and parking when viewport-filling rows reorder.
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, UniqueKey};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{
    Center, CustomScrollView, Directionality, GlobalKey, KeepAlive, Semantics, SizedBox, Sliver,
    SliverFillViewport, Widget, internal::Key,
};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LifeEvent {
    Mount(u8),
    Drop(u8),
}

struct State<const SLOT: u8>(Rc<RefCell<Vec<LifeEvent>>>);

impl<const SLOT: u8> Drop for State<SLOT> {
    fn drop(&mut self) {
        self.0.borrow_mut().push(LifeEvent::Drop(SLOT));
    }
}

fn fill(slot: u8) -> Color {
    Color::rgba(slot, 143, 109, 255)
}

fn row<const SLOT: u8>(log: &Rc<RefCell<Vec<LifeEvent>>>, key: Option<Key>, keep: bool) -> Widget {
    let log = log.clone();
    let stateful = Widget::with_mounted_value(
        move || {
            log.borrow_mut().push(LifeEvent::Mount(SLOT));
            State::<SLOT>(log.clone())
        },
        |_, _| {
            Semantics::new(Widget::box_(Size::new(100., 30.), fill(SLOT)))
                .label(format!("child {SLOT}"))
                .into()
        },
    );
    let child = if let Some(key) = key {
        stateful.with_key(key)
    } else {
        stateful
    };
    KeepAlive::new(keep, child).into()
}

#[derive(Clone, Copy)]
enum KeyMode {
    None,
    Global,
    Unique,
    Value,
}

fn keyed(mode: KeyMode) -> [Option<Key>; 3] {
    std::array::from_fn(|i| match mode {
        KeyMode::None => None,
        KeyMode::Global => Some(GlobalKey::new().into()),
        KeyMode::Unique => Some(UniqueKey::new().into()),
        KeyMode::Value => Some((i as u64).into()),
    })
}

fn view(children: [Widget; 3]) -> Widget {
    let sliver = Box::new(SliverFillViewport::new(children)) as Box<dyn Sliver>;
    Directionality::new(
        TextDirection::Ltr,
        Center::new(
            SizedBox::new()
                .height(100.)
                .child(CustomScrollView::new([sliver]).cache_extent(0.)),
        ),
    )
    .into()
}

fn show(runtime: &mut Runtime, visible: u8) {
    let (paint, _) = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let colors: Vec<_> = paint
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. } => (0..3).find(|&i| fill(i) == *color),
            _ => None,
        })
        .collect();
    assert_eq!(colors, [visible]);
    let tree = runtime.tree().semantics();
    let label = format!("child {visible}");
    let labels: Vec<_> = tree
        .iter()
        .filter_map(|(_, node)| {
            node.label
                .as_deref()
                .filter(|label| label.starts_with("child "))
        })
        .collect();
    assert_eq!(labels, [label.as_str()]);
}

fn verify(keep: bool, mode: KeyMode, parked: bool) {
    use LifeEvent::{Drop, Mount};
    let history = Rc::new(RefCell::new(Vec::new()));
    let keys = keyed(mode);
    let rows = [
        row::<0>(&history, keys[0].clone(), keep),
        row::<1>(&history, keys[1].clone(), keep),
        row::<2>(&history, keys[2].clone(), keep),
    ];
    let mut runtime = Runtime::new(view(rows.clone())).unwrap();
    show(&mut runtime, 0);
    assert_eq!(*history.borrow(), [Mount(0)]);
    let old = keys[0]
        .as_ref()
        .map(|key| runtime.tree().element_with_key(key).unwrap());
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(
            root,
            view([rows[2].clone(), rows[1].clone(), rows[0].clone()]),
        )
        .unwrap();
    show(&mut runtime, 2);
    let history = history.borrow();
    assert_eq!(
        history.iter().filter(|&&event| event == Mount(2)).count(),
        1
    );
    assert!(!history.contains(&Mount(1)));
    assert_eq!(history.contains(&Drop(0)), !parked, "lifecycle {history:?}");
    assert!(!history.contains(&Drop(2)));
    if let Some(old) = old {
        assert_eq!(runtime.tree().element_exists(old), parked);
        if parked {
            assert_eq!(
                runtime.tree().element_with_key(keys[0].as_ref().unwrap()),
                Some(old),
            );
        }
    }
}

#[test]
fn keep_alive_without_a_key_does_not_retain_a_reordered_child() {
    verify(true, KeyMode::None, false);
}

#[test]
fn an_unkeyed_and_unretained_child_disposes_when_reordered_offscreen() {
    verify(false, KeyMode::None, false);
}

#[test]
fn a_global_key_alone_does_not_retain_the_child_offscreen() {
    verify(false, KeyMode::Global, false);
}

#[test]
fn a_retained_global_key_is_parked_when_reordered_offscreen() {
    verify(true, KeyMode::Global, true);
}

#[test]
fn a_retained_unique_key_is_parked_when_reordered_offscreen() {
    verify(true, KeyMode::Unique, true);
}

#[test]
fn a_retained_value_key_is_parked_when_reordered_offscreen() {
    verify(true, KeyMode::Value, true);
}

fn visible_sliver(children: impl IntoIterator<Item = Widget>, filling: bool) -> Widget {
    use incular_widgets::SliverList;
    let sliver: Box<dyn Sliver> = if filling {
        Box::new(SliverFillViewport::new(children).viewport_fraction(0.1))
    } else {
        Box::new(SliverList::list(children))
    };
    Directionality::new(
        TextDirection::Ltr,
        Center::new(
            SizedBox::new()
                .height(100.)
                .child(CustomScrollView::new([sliver]).cache_extent(0.)),
        ),
    )
    .into()
}

fn show_in_order(runtime: &mut Runtime, visible: &[u8]) {
    let (paint, _) = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let colors: Vec<_> = paint
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. } => (0..3).find(|&i| fill(i) == *color),
            _ => None,
        })
        .collect();
    assert_eq!(colors, visible);
}

fn replace_visible(runtime: &mut Runtime, scene: Widget, expected: &[u8]) {
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene)
        .unwrap();
    show_in_order(runtime, expected);
}

fn verify_visible_swaps(filling: bool, swaps: &[(usize, usize)], anonymous: u8) {
    use LifeEvent::{Drop, Mount};
    let history = Rc::new(RefCell::new(Vec::new()));
    let keys: [Option<Key>; 3] =
        std::array::from_fn(|i| (i != anonymous as usize).then(|| UniqueKey::new().into()));
    let rows = [
        row::<0>(&history, keys[0].clone(), true),
        row::<1>(&history, keys[1].clone(), !filling),
        row::<2>(&history, keys[2].clone(), filling),
    ];
    let scene = |order: [u8; 3]| visible_sliver(order.map(|i| rows[i as usize].clone()), filling);
    let mut order = [0_u8, 1, 2];
    let mut runtime = Runtime::new(scene(order)).unwrap();
    show_in_order(&mut runtime, &order);
    let identities: [Option<_>; 3] = keys.each_ref().map(|key| {
        key.as_ref()
            .map(|key| runtime.tree().element_with_key(key).unwrap())
    });
    for &(first, second) in swaps {
        order.swap(first, second);
        replace_visible(&mut runtime, scene(order), &order);
    }
    let trace = history.borrow();
    assert!(trace.contains(&Drop(anonymous)), "{trace:?}");
    for slot in [0_u8, 1, 2].into_iter().filter(|&slot| slot != anonymous) {
        assert!(!trace.contains(&Drop(slot)), "{trace:?}");
        assert_eq!(
            trace.iter().filter(|&&event| event == Mount(slot)).count(),
            1
        );
        let index = slot as usize;
        assert_eq!(
            runtime
                .tree()
                .element_with_key(keys[index].as_ref().unwrap()),
            identities[index]
        );
    }
}

#[test]
fn filling_slivers_keep_both_keyed_children_during_visible_moves() {
    verify_visible_swaps(true, &[(0, 2), (0, 1), (1, 2), (0, 1)], 2);
}

#[test]
fn natural_sliver_rows_keep_keyed_state_through_visible_moves() {
    verify_visible_swaps(false, &[(0, 2), (1, 2), (1, 2), (0, 1), (0, 2), (0, 1)], 1);
}

#[test]
fn removing_a_visible_key_disposes_it_without_losing_the_other_key() {
    use LifeEvent::Drop;
    let history = Rc::new(RefCell::new(Vec::new()));
    let key: Key = UniqueKey::new().into();
    let removed: Key = UniqueKey::new().into();
    let first = row::<0>(&history, Some(key.clone()), true);
    let second = row::<1>(&history, None, true);
    let third = row::<2>(&history, Some(removed.clone()), false);
    let mut runtime = Runtime::new(visible_sliver(
        [first.clone(), second.clone(), third],
        false,
    ))
    .unwrap();
    show_in_order(&mut runtime, &[0, 1, 2]);
    let original = runtime.tree().element_with_key(&key).unwrap();
    replace_visible(
        &mut runtime,
        visible_sliver([second, first], false),
        &[1, 0],
    );
    assert_eq!(runtime.tree().element_with_key(&key), Some(original));
    assert!(runtime.tree().element_with_key(&removed).is_none());
    let trace = history.borrow();
    assert!(!trace.contains(&Drop(0)));
    assert!(trace.contains(&Drop(1)));
    assert!(trace.contains(&Drop(2)));
}

fn verify_repeated_swaps(keep_second: bool) {
    use LifeEvent::{Drop, Mount};
    let history = Rc::new(RefCell::new(Vec::new()));
    let first: Key = GlobalKey::new().into();
    let second: Key = if keep_second {
        GlobalKey::new().into()
    } else {
        UniqueKey::new().into()
    };
    let rows = [
        row::<0>(&history, Some(first.clone()), true),
        row::<1>(&history, Some(second.clone()), keep_second),
        row::<2>(&history, None, true),
    ];
    let build = |order: [usize; 3]| view(order.map(|i| rows[i].clone()));
    let mut runtime = Runtime::new(build([0, 1, 2])).unwrap();
    show(&mut runtime, 0);
    let first_element = runtime.tree().element_with_key(&first).unwrap();
    let root = runtime.tree().root().unwrap();

    runtime.schedule_update(root, build([2, 1, 0])).unwrap();
    show(&mut runtime, 2);
    assert!(runtime.tree().element_with_key(&second).is_none());
    assert_eq!(*history.borrow(), [Mount(0), Mount(2)]);
    assert_eq!(runtime.tree().element_with_key(&first), Some(first_element));

    runtime.schedule_update(root, build([1, 2, 0])).unwrap();
    show(&mut runtime, 1);
    let second_element = runtime.tree().element_with_key(&second).unwrap();
    assert!(history.borrow().contains(&Drop(2)));
    assert_eq!(runtime.tree().element_with_key(&first), Some(first_element));

    runtime.schedule_update(root, build([1, 0, 2])).unwrap();
    show(&mut runtime, 1);
    assert_eq!(runtime.tree().element_with_key(&first), Some(first_element));
    assert_eq!(
        runtime.tree().element_with_key(&second),
        Some(second_element)
    );

    runtime.schedule_update(root, build([0, 1, 2])).unwrap();
    show(&mut runtime, 0);
    let trace = history.borrow();
    for slot in 0..3 {
        assert_eq!(
            trace.iter().filter(|&&event| event == Mount(slot)).count(),
            1
        );
    }
    assert_eq!(runtime.tree().element_with_key(&first), Some(first_element));
    assert!(!trace.contains(&Drop(0)));
    assert_eq!(runtime.tree().element_exists(second_element), keep_second);
    assert_eq!(trace.contains(&Drop(1)), !keep_second);
}

#[test]
fn repeated_swaps_move_both_parked_global_keys_without_losing_either_state() {
    verify_repeated_swaps(true);
}

#[test]
fn repeated_swaps_park_the_retained_key_but_dispose_the_non_retained_key() {
    verify_repeated_swaps(false);
}

fn delegate_row<const SLOT: u8>(
    log: &Rc<RefCell<Vec<LifeEvent>>>,
    key: Option<Key>,
    keep: bool,
) -> Widget {
    use incular_widgets::{AutomaticKeepAliveClient, AutomaticKeepAliveClientController};
    let client = AutomaticKeepAliveClientController::new(keep);
    let widget: Widget =
        AutomaticKeepAliveClient::new(client, row::<SLOT>(log, None, false)).into();
    if let Some(key) = key {
        widget.with_key(key)
    } else {
        widget
    }
}

fn delegate_view(children: [Widget; 3]) -> Widget {
    use incular_widgets::SliverChildBuilderDelegate;
    let children = Rc::new(children);
    let lookup = children.clone();
    let delegate = SliverChildBuilderDelegate::new(move |index| children.get(index).cloned())
        .child_count(3)
        .find_child_index_callback(move |key| {
            lookup.iter().position(|child| child.key() == Some(key))
        });
    let sliver = Box::new(SliverFillViewport::delegate(delegate)) as Box<dyn Sliver>;
    Directionality::new(
        TextDirection::Ltr,
        Center::new(
            SizedBox::new()
                .height(100.)
                .child(CustomScrollView::new([sliver]).cache_extent(0.)),
        ),
    )
    .into()
}

fn verify_delegate_swaps(retained: Key) {
    use LifeEvent::{Drop, Mount};
    let history = Rc::new(RefCell::new(Vec::new()));
    let global: Key = GlobalKey::new().into();
    let rows = [
        delegate_row::<0>(&history, Some(retained.clone()), true),
        delegate_row::<1>(&history, Some(global.clone()), false),
        delegate_row::<2>(&history, None, true),
    ];
    let build = |order: [u8; 3]| delegate_view(order.map(|i| rows[i as usize].clone()));
    let mut runtime = Runtime::new(build([0, 1, 2])).unwrap();
    show(&mut runtime, 0);
    let old = runtime.tree().element_with_key(&retained).unwrap();
    let root = runtime.tree().root().unwrap();
    for (order, visible) in [
        ([2, 1, 0], 2),
        ([1, 2, 0], 1),
        ([1, 0, 2], 1),
        ([0, 1, 2], 0),
    ] {
        runtime.schedule_update(root, build(order)).unwrap();
        show(&mut runtime, visible);
        assert_eq!(runtime.tree().element_with_key(&retained), Some(old));
    }
    let trace = history.borrow();
    assert_eq!(trace.iter().filter(|&&event| event == Mount(0)).count(), 1);
    assert!(!trace.contains(&Drop(0)));
    assert!(trace.contains(&Drop(1)));
    assert!(trace.contains(&Drop(2)));
    assert!(runtime.tree().element_with_key(&global).is_none());
}

#[test]
fn a_viewport_delegate_reuses_the_keyed_page_when_it_returns_from_parking() {
    verify_delegate_swaps(UniqueKey::new().into());
}

#[test]
fn a_viewport_delegate_keeps_a_global_key_on_the_original_child_across_moves() {
    verify_delegate_swaps(GlobalKey::new().into());
}
