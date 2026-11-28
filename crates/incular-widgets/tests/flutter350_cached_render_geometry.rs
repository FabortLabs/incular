//! Matched Flutter 3.50 cached-intrinsic and baseline contracts.
use std::{cell::Cell, rc::Rc};

use incular_widgets::{ConstraintsTransformBox, SizedBox, Widget, internal::WidgetTree};

#[test]
fn intrinsic_measurements_are_memoized_by_axis_kind_and_cross_extent() {
    let calls = Rc::new(Cell::new(0));
    let widget = |width| {
        let calls = Rc::clone(&calls);
        Widget::from(ConstraintsTransformBox::new(
            move |input| {
                calls.set(calls.get() + 1);
                input
            },
            SizedBox::new().width(width).height(18.),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(widget(14.)).unwrap();
    let render = tree.render_id(root).unwrap();
    let queries: [fn(&WidgetTree, _, f32) -> Option<f32>; 4] = [
        WidgetTree::min_intrinsic_width,
        WidgetTree::max_intrinsic_width,
        WidgetTree::min_intrinsic_height,
        WidgetTree::max_intrinsic_height,
    ];

    assert_eq!(calls.get(), 0);
    for (index, probe) in queries.iter().enumerate() {
        let expected = Some(if index < 2 { 14. } else { 18. });
        for extent in [0., 100., 200.] {
            assert_eq!(probe(&tree, render, extent), expected);
        }
        assert_eq!(calls.get(), (index + 1) * 3);
        for extent in [0., 100., 200.] {
            assert_eq!(probe(&tree, render, extent), expected);
        }
        assert_eq!(calls.get(), (index + 1) * 3, "same inputs reuse their dry result");
    }
    for (index, probe) in queries.iter().enumerate().rev() {
        let expected = Some(if index < 2 { 14. } else { 18. });
        for extent in [200., 100., 0.] {
            assert_eq!(probe(&tree, render, extent), expected);
        }
    }
    assert_eq!(calls.get(), 12);
    assert_eq!(tree.element_layout_size(root), None);

    // Updating the existing render object's configuration invalidates all
    // four query classes without first requiring a layout pass.
    tree.update(root, widget(28.)).unwrap();
    assert_eq!(tree.render_id(root), Some(render));
    assert_eq!(tree.min_intrinsic_width(render, 100.), Some(28.));
    assert_eq!(tree.min_intrinsic_width(render, 100.), Some(28.));
    assert_eq!(calls.get(), 13);

    // An update below the same wrapper must also refresh its dry answer.
    let child = tree.children(root).unwrap()[0];
    tree.update(child, SizedBox::new().width(36.).height(19.).into()).unwrap();
    assert_eq!(tree.render_id(root), Some(render));
    assert_eq!(tree.min_intrinsic_width(render, 100.), Some(36.));
    assert_eq!(tree.min_intrinsic_width(render, 100.), Some(36.));
    assert_eq!(calls.get(), 14);
}
