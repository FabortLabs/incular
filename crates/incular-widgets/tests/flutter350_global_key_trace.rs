//! GlobalKey removal and same-frame adoption have distinct retained traces.

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_widgets::{
    Column, GlobalKey, GlobalKeyLifecyclePhase as Phase, Placeholder, Stack, Widget,
    internal::{Key, WidgetTree},
};

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(80., 40.)))
        .unwrap();
}

fn keyed(key: GlobalKey) -> Widget {
    Widget::box_(Size::new(10., 10.), Color::WHITE).with_key(key)
}

#[test]
fn a_removed_global_key_reports_deactivation_and_final_discard_only_when_enabled() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    assert!(!tree.global_key_lifecycle_tracing_enabled());
    assert!(tree.take_global_key_lifecycle_trace().events.is_empty());
    assert!(tree.set_global_key_lifecycle_tracing(true));
    assert!(!tree.set_global_key_lifecycle_tracing(true));

    let key = GlobalKey::new();
    tree.update(root, Stack::new([keyed(key)]).into()).unwrap();
    layout(&mut tree);
    let owner = tree.element_with_key(&Key::Global(key)).unwrap();
    assert!(tree.take_global_key_lifecycle_trace().events.is_empty());

    tree.update(root, Stack::new([Placeholder::new()]).into())
        .unwrap();
    layout(&mut tree);
    let report = tree.take_global_key_lifecycle_trace();
    let [deactivated, discarded] = report.events.as_slice() else {
        panic!("{report:?}");
    };
    assert_eq!(deactivated.phase, Phase::Deactivated);
    assert_eq!(discarded.phase, Phase::Discarded);
    assert_eq!((deactivated.key, discarded.key), (key, key));
    assert_eq!((deactivated.element, discarded.element), (owner, owner));
    assert!(deactivated.to_string().starts_with("Deactivated "));
    assert!(
        discarded
            .to_string()
            .ends_with("from inactive elements list.")
    );
    assert!(!tree.element_exists(owner));
    assert_eq!(report.dropped, 0);
    assert!(tree.take_global_key_lifecycle_trace().events.is_empty());
    assert!(tree.set_global_key_lifecycle_tracing(false));

    let another = GlobalKey::new();
    tree.update(root, Stack::new([keyed(another)]).into())
        .unwrap();
    layout(&mut tree);
    tree.update(root, Stack::new(Vec::<Widget>::new()).into())
        .unwrap();
    layout(&mut tree);
    assert!(tree.take_global_key_lifecycle_trace().events.is_empty());
}

#[test]
fn a_reparented_global_element_is_adopted_not_discarded() {
    let key = GlobalKey::new();
    let make = |in_first| {
        let (left, right) = if in_first {
            (vec![keyed(key)], vec![])
        } else {
            (vec![], vec![keyed(key)])
        };
        Widget::from(Column::new([Column::new(left), Column::new(right)]))
    };
    let mut tree = WidgetTree::new();
    tree.set_global_key_lifecycle_tracing(true);
    let root = tree.mount(make(true)).unwrap();
    layout(&mut tree);
    let id = tree.element_with_key(&Key::Global(key)).unwrap();
    tree.update(root, make(false)).unwrap();
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&Key::Global(key)), Some(id));
    let report = tree.take_global_key_lifecycle_trace();
    assert_eq!(
        report
            .events
            .iter()
            .map(|event| event.phase)
            .collect::<Vec<_>>(),
        [Phase::Deactivated, Phase::Adopted]
    );
    assert!(report.events.iter().all(|event| event.element == id));
}

#[test]
fn the_trace_is_bounded_and_reports_omitted_events() {
    let mut tree = WidgetTree::new();
    tree.set_global_key_lifecycle_tracing(true);
    let root = tree
        .mount(Stack::new((0..140).map(|_| keyed(GlobalKey::new()))).into())
        .unwrap();
    layout(&mut tree);
    tree.update(root, Stack::new(Vec::<Widget>::new()).into())
        .unwrap();
    layout(&mut tree);
    let report = tree.take_global_key_lifecycle_trace();
    assert_eq!(report.events.len(), 256);
    assert_eq!(report.dropped, 24);
}
