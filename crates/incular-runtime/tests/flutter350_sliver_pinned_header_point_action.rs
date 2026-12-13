use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_semantics::SemanticAction;
use incular_widgets::{
    CustomScrollView, Directionality, Semantics, SizedBox, Sliver, SliverHeaderScrollBehavior,
    SliverList, SliverPersistentHeader, Widget,
};

// See the Flutter probe for the exact mounted header and row controls.
#[test]
fn a_pinned_header_and_its_exposed_row_receive_separate_semantic_taps() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let header_calls = calls.clone();
    let row_calls = calls.clone();
    let position = ScrollController::new().with_initial_scroll_offset(150.);
    let header = SliverPersistentHeader::with_delegate(56., 100., move |_, _| {
        let calls = header_calls.clone();
        Semantics::new(SizedBox::expand())
            .container(true)
            .label("header")
            .on_tap(move || calls.borrow_mut().push("header"))
    })
    .scroll_behavior(SliverHeaderScrollBehavior::Pinned);
    let row = Semantics::new(SizedBox::new().height(200.))
        .container(true)
        .label("row zero")
        .on_tap(move || row_calls.borrow_mut().push("row zero"));
    let rows = std::iter::once(Widget::from(row))
        .chain((0..9).map(|_| Widget::from(SizedBox::new().height(200.))));
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(header), Box::new(SliverList::list(rows))];

    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new(slivers).controller(position.clone()),
        )
        .into(),
    )
    .unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(position.offset(), 150.);
    let bounds = |label| {
        runtime
            .tree()
            .semantics()
            .iter()
            .find_map(|(_, node)| (node.label.as_deref() == Some(label)).then_some(node.bounds))
            .unwrap()
    };
    assert_eq!(
        bounds("header"),
        Rect::from_origin_size(Offset::ZERO, Size::new(800., 56.))
    );
    assert_eq!(
        bounds("row zero"),
        Rect::from_origin_size(Offset::new(0., 56.), Size::new(800., 94.))
    );

    for (y, expected) in [(25., "header"), (80., "row zero")] {
        assert!(runtime.dispatch_semantic_action_at(Offset::new(20., y), SemanticAction::Activate));
        assert_eq!(std::mem::take(&mut *calls.borrow_mut()), [expected]);
    }
    assert!(!runtime.dispatch_semantic_action_at(Offset::new(800., 80.), SemanticAction::Activate));
    assert!(calls.borrow().is_empty());
}
