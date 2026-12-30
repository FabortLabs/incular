//! Scoped parity probe for Flutter 3.50.0 framework_test.dart:1393.
use std::{cell::RefCell, rc::Rc};

use incular_animation::scheduler::add_post_frame_callback;
use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::{Runtime, Signal};
use incular_widgets::{Builder, Column, LayoutBuilder, SizedBox, Widget};

#[derive(Default, Debug, PartialEq, Eq)]
struct Probe {
    attempted: bool,
    immediately_after_attempt: u32,
    scheduled: bool,
}

#[test]
fn mutating_a_signal_inside_the_layout_builder_rebuilds_its_readers_in_the_next_frame() {
    let value = Signal::new(0_u32);
    let probe = Rc::new(RefCell::new(Probe::default()));
    let read = Widget::from(Builder::new({
        let value = value.clone();
        move |_| SizedBox::square(10. + (10 * value.get()) as f32).into()
    }))
    .with_key("changing geometry");

    let trigger = Widget::from(LayoutBuilder::new({
        let value = value.clone();
        let probe = probe.clone();
        move |_, _| {
            if !probe.borrow().attempted {
                probe.borrow_mut().attempted = true;
                assert!(value.set(7));
                probe.borrow_mut().immediately_after_attempt = value.get_untracked();
                add_post_frame_callback({
                    let value = value.clone();
                    let probe = probe.clone();
                    move |_| {
                        assert!(value.set(1));
                        probe.borrow_mut().scheduled = true;
                    }
                });
            }
            SizedBox::shrink().into()
        }
    }));
    let mut runtime = Runtime::new(Column::new([read, trigger]).into()).unwrap();
    let bounds = Constraints::tight(Size::new(100., 100.));
    runtime.run_frame(bounds).unwrap();
    let tree = runtime.tree();
    let id = tree.element_with_key(&"changing geometry".into()).unwrap();
    assert_eq!(tree.element_layout_size(id), Some(Size::new(10., 10.)));
    assert_eq!(value.get_untracked(), 1);
    {
        let outcome = probe.borrow();
        assert!(outcome.attempted && outcome.scheduled);
        // Reported, but not a panic: that would close the app on the web.
        assert_eq!(outcome.immediately_after_attempt, 7);
    }

    runtime.run_frame(bounds).unwrap();
    assert_eq!(
        runtime.tree().element_with_key(&"changing geometry".into()),
        Some(id)
    );
    assert_eq!(
        runtime.tree().element_layout_size(id),
        Some(Size::new(20., 20.))
    );
    runtime.tree().verify_invariants().unwrap();
}
