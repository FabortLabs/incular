//! Pending child rebuilds must not run before an updated LayoutBuilder.

use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_widgets::{
    Column, GlobalKey, LayoutBuilder, StateSetter, StatefulBuilder, Widget,
    internal::{Key, WidgetTree},
};

type Trace = Rc<RefCell<Vec<(bool, usize, usize)>>>;
type Setter = Rc<RefCell<Option<StateSetter>>>;

fn descriptor(
    order: &'static [usize],
    keys: Rc<Vec<Option<GlobalKey>>>,
    replacement: bool,
    offset: usize,
    trace: Trace,
    pending: Setter,
) -> Widget {
    LayoutBuilder::new(move |_, _| {
        Column::new(order.iter().copied().enumerate().map(|(position, item)| {
            let trace = trace.clone();
            let pending = pending.clone();
            let key = keys[item];
            StatefulBuilder::new(move |_, setter| {
                if !replacement && position == 1 {
                    pending.replace(Some(setter));
                    trace.borrow_mut().push((false, position, item));
                } else if replacement && position >= offset {
                    trace.borrow_mut().push((true, position, item));
                }
                let child = Widget::box_(Size::new(10., 10.), Color::WHITE);
                key.map_or(child.clone(), |key| child.with_key(key))
            })
        }))
        .into()
    })
    .into()
}

fn compare(
    initial: &'static [usize],
    replacement: &'static [usize],
    keyed: &[bool],
    offset: usize,
) {
    let keys = Rc::new(
        keyed
            .iter()
            .map(|&keyed| keyed.then(GlobalKey::new))
            .collect::<Vec<_>>(),
    );
    let trace = Trace::default();
    let pending = Setter::default();
    let constraints = Constraints::tight(Size::new(100., 100.));
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(descriptor(
            initial,
            keys.clone(),
            false,
            offset,
            trace.clone(),
            pending.clone(),
        ))
        .unwrap();
    tree.layout(constraints).unwrap();
    let initially_mounted = keys
        .iter()
        .map(|key| {
            key.map(|key| {
                let element = tree.element_with_key(&Key::Global(key)).unwrap();
                (element, tree.render_id(element).unwrap())
            })
        })
        .collect::<Vec<_>>();
    trace.borrow_mut().clear();
    let dirty = pending.borrow().clone().unwrap();
    assert!(dirty.set_state(|| {}));
    tree.update(
        root,
        descriptor(
            replacement,
            keys.clone(),
            true,
            offset,
            trace.clone(),
            pending,
        ),
    )
    .unwrap();
    tree.layout(constraints).unwrap();

    let expected = replacement
        .iter()
        .copied()
        .enumerate()
        .skip(offset)
        .map(|(position, item)| (true, position, item))
        .collect::<Vec<_>>();
    assert_eq!(
        *trace.borrow(),
        expected,
        "no stale child build before parent relayout"
    );
    for (position, item) in replacement.iter().copied().enumerate() {
        if let Some(key) = keys[item] {
            let element = tree.element_with_key(&Key::Global(key)).unwrap();
            assert_eq!(
                Some((element, tree.render_id(element).unwrap())),
                initially_mounted[item]
            );
            assert_eq!(
                tree.element_bounds(element).unwrap().origin.y,
                position as f32 * 10.
            );
        }
    }
}

#[test]
fn early_dirty_child_moves_backward_under_the_updated_layout_builder() {
    compare(&[0, 1], &[1, 0], &[true, true], 0);
}

#[test]
fn early_dirty_child_moves_forward_under_the_updated_layout_builder() {
    compare(&[0, 1, 2], &[0, 2, 1], &[true, true, true], 1);
}

#[test]
fn only_the_moving_child_needs_a_global_key() {
    compare(&[0, 1, 2], &[0, 2, 1], &[false, true, false], 1);
}

#[test]
fn a_keyed_page_reattaches_at_zero_when_the_old_owner_and_second_page_leave() {
    use incular_animation::Curve;
    use incular_config::TextDirection;
    use incular_core::time::{Duration, Instant};
    use incular_widgets::{Directionality, PageController, PageView, Text};

    let old = PageController::new();
    let replacement = PageController::new();
    let state = Rc::new(RefCell::new((old.clone(), 2)));
    let set_state = Setter::default();
    let key1 = GlobalKey::new();
    let key2 = GlobalKey::new();
    let builder = StatefulBuilder::new({
        let state = state.clone();
        let set_state = set_state.clone();
        move |_, setter| {
            set_state.replace(Some(setter));
            let (controller, count) = state.borrow().clone();
            let pages = [("key1", key1), ("key2", key2)]
                .into_iter()
                .take(count)
                .map(|(label, key)| Widget::from(Text::new(label)).with_key(key));
            PageView::new(pages).controller(controller).into()
        }
    });
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, builder).into())
        .unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    let start = Instant::now();
    let frame = |tree: &mut WidgetTree, offset| {
        let now = start + Duration::from_millis(offset);
        tree.pump_scroll_flings(now, false);
        tree.update_compositor(now).unwrap();
        tree.layout(constraints).unwrap();
    };
    frame(&mut tree, 0);
    assert_eq!(old.page(), Some(0.));
    assert!(old.animate_to_page(1, Duration::from_millis(300), Curve::Ease));
    frame(&mut tree, 16);
    frame(&mut tree, 1016);
    assert_eq!(old.page(), Some(1.));
    assert!(tree.element_with_key(&Key::Global(key2)).is_some());

    let update = set_state.borrow().clone().unwrap();
    assert!(update.set_state(|| {
        state.replace((replacement.clone(), 1));
    }));
    frame(&mut tree, 2016);
    assert_eq!(replacement.page(), Some(0.));
    assert!(!old.has_clients());
    assert!(tree.element_with_key(&Key::Global(key1)).is_some());
    assert!(tree.element_with_key(&Key::Global(key2)).is_none());
}
