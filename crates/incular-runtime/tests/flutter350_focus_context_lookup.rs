//! Focus lookup and dependent rebuilds in a real retained view.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, Column, Focus, FocusNode, FocusScope, FocusScopeNode, SizedBox, Widget,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(400., 300.)))
        .unwrap();
}

#[test]
fn a_dependent_lookup_rebuilds_for_its_nearest_node_but_a_read_does_not() {
    let root = FocusScopeNode::new();
    let first = FocusNode::new();
    let second = FocusNode::new();
    let observed = Rc::new(RefCell::new(Vec::new()));
    let reads = Rc::new(Cell::new(0));

    let scope_check = Builder::new({
        let expected = root.scope_focus_node();
        move |context| {
            assert!(Focus::maybe_of_context(context, false, false).is_none());
            assert_eq!(
                Focus::maybe_of_context(context, true, false),
                Some(expected.clone())
            );
            SizedBox::shrink().into()
        }
    });
    let consumer = Builder::new({
        let observed = observed.clone();
        let expected = first.clone();
        move |context| {
            assert_eq!(
                Focus::maybe_of_context(context, false, true),
                Some(expected.clone())
            );
            observed.borrow_mut().push(Focus::is_at(context));
            SizedBox::square(10.).into()
        }
    });
    let reader = Builder::new({
        let reads = reads.clone();
        let expected = first.clone();
        move |context| {
            assert_eq!(
                Focus::maybe_of_context(context, false, false),
                Some(expected.clone())
            );
            reads.set(reads.get() + 1);
            SizedBox::square(10.).into()
        }
    });
    let mut runtime = Runtime::new(
        FocusScope::new(Column::new([
            Widget::from(scope_check),
            Focus::new(Column::new([consumer, reader]))
                .node(first.clone())
                .into(),
            Focus::new(SizedBox::square(10.))
                .node(second.clone())
                .into(),
        ]))
        .node(root)
        .into(),
    )
    .unwrap();

    frame(&mut runtime);
    assert_eq!(&*observed.borrow(), &[false]);
    assert_eq!(reads.get(), 1);
    first.request_focus();
    frame(&mut runtime);
    assert!(first.has_primary_focus());
    assert_eq!(&*observed.borrow(), &[false, true]);
    assert_eq!(reads.get(), 1);
    second.request_focus();
    frame(&mut runtime);
    assert!(second.has_primary_focus());
    assert_eq!(&*observed.borrow(), &[false, true, false]);
    assert_eq!(reads.get(), 1);
}
