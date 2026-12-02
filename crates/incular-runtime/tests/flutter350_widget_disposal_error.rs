//! Flutter 3.50.0 framework_test.dart:2153: a throwing disposer does not keep its child active.
use std::{
    cell::{Cell, RefCell},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{FlutterError, Size};
use incular_runtime::Runtime;
use incular_widgets::{Column, Directionality, GlobalKey, Text, Widget, internal::Key};

struct Cleanup {
    count: Rc<Cell<u32>>,
    throws: bool,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        self.count.set(self.count.get() + 1);
        assert!(!self.throws, "kaboom");
    }
}

fn tracked(title: &'static str, key: GlobalKey, count: &Rc<Cell<u32>>, throws: bool) -> Widget {
    let count = count.clone();
    Widget::with_mounted_value(
        move || Cleanup {
            count: count.clone(),
            throws,
        },
        move |_, _| Widget::from(Text::new(title)).with_key(key),
    )
}

fn scene(children: impl IntoIterator<Item = Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, Column::new(children)).into()
}

#[test]
fn a_panicking_state_cleanup_does_not_leave_a_child_element_or_render_alive() {
    let failed = Rc::new(Cell::new(0));
    let succeeded = Rc::new(Cell::new(0));
    let lost = GlobalKey::new();
    let neighbor = GlobalKey::new();
    let mut runtime = Runtime::new(scene([
        tracked("retired after error", lost, &failed, true),
        tracked("retired normally", neighbor, &succeeded, false),
    ]))
    .unwrap();
    runtime.set_platform_semantics_enabled(true);
    let viewport = Constraints::tight(Size::new(800., 600.));
    assert!(runtime.run_frame(viewport).is_ok());
    let old = runtime.tree().element_with_key(&Key::Global(lost)).unwrap();
    let old_render = runtime.tree().render_id(old).unwrap();
    assert!(runtime.tree().render_size(old_render).is_some());
    let root = runtime.tree().root().unwrap();

    runtime
        .schedule_update(root, scene([Text::new("replacement").into()]))
        .unwrap();
    let errors = Rc::new(RefCell::new(Vec::new()));
    let result = FlutterError::with_error_handler(
        {
            let errors = errors.clone();
            move |details| errors.borrow_mut().push(details.to_string())
        },
        || catch_unwind(AssertUnwindSafe(|| runtime.run_frame(viewport))),
    );
    assert!(
        result.is_ok_and(|frame| frame.is_ok()),
        "the disposer must report rather than unwind the frame"
    );
    assert_eq!((failed.get(), succeeded.get()), (1, 1));
    assert_eq!(errors.borrow().len(), 1);
    assert!(errors.borrow()[0].contains("kaboom"));
    assert_eq!(runtime.tree().element_with_key(&Key::Global(lost)), None);
    assert_eq!(
        runtime.tree().element_with_key(&Key::Global(neighbor)),
        None
    );
    assert_eq!(runtime.tree().render_id(old), None);
    assert_eq!(runtime.tree().render_size(old_render), None);
    assert!(
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("replacement"))
    );
    assert!(runtime.run_frame(viewport).is_ok());
    assert_eq!((failed.get(), succeeded.get()), (1, 1));
}
