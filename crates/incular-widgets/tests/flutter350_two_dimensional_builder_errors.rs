//! Mounted callbacks report one error without losing the two-dimensional viewport.
#![cfg(panic = "unwind")]

use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, FlutterError, Size};
use incular_rendering::PaintCommand;
use incular_scroll::ScrollController;
use incular_widgets::{
    ChildVicinity, TwoDimensionalChildDelegate, TwoDimensionalViewport, Widget,
    internal::WidgetTree,
};

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(80., 60.)))
        .unwrap();
}

fn fallback_drawn(tree: &mut WidgetTree) -> bool {
    let expected = if cfg!(debug_assertions) {
        0xf0900000
    } else {
        0xf0c0c0c0
    };
    tree.paint().expanded().commands().iter().any(|command| {
        matches!(command, PaintCommand::Rect { color, .. } if color.to_argb32() == expected)
    })
}

fn check(count: usize) {
    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let reports = Rc::new(RefCell::new(Vec::new()));
    let scene = |recover: bool| {
        let delegate = TwoDimensionalChildDelegate::new(1, count, {
            let calls = calls.clone();
            move |at| {
                calls.borrow_mut().push(at);
                match at.x_index {
                    0 if !recover => panic!("Builder error!"),
                    1 => None,
                    i => Some(Widget::box_(Size::new(20., 20.), Color::WHITE).with_key(i as u64)),
                }
            }
        })
        .add_repaint_boundaries(false)
        .add_automatic_keep_alives(false);
        TwoDimensionalViewport::new(delegate, horizontal.clone(), vertical.clone(), 20., 20.).into()
    };
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            let mut tree = WidgetTree::new();
            let root = tree.mount(scene(false)).unwrap();
            frame(&mut tree);
            assert_eq!(*reports.borrow(), ["Builder error!"]);
            assert!(fallback_drawn(&mut tree));
            let horizontal_lease = horizontal.attachment_id().unwrap();
            let vertical_lease = vertical.attachment_id().unwrap();
            let expected: Vec<_> = (0..count).map(|x| ChildVicinity::new(x, 0)).collect();
            assert_eq!(*calls.borrow(), expected);
            if count == 3 {
                // A missing cell is not an end-of-list marker.
                assert!(tree.element_with_key(&1_u64.into()).is_none());
                let tail = tree.element_with_key(&2_u64.into()).unwrap();
                assert_eq!(tree.element_bounds(tail).unwrap().origin.x, 40.);
            }

            frame(&mut tree);
            assert_eq!(*reports.borrow(), ["Builder error!"]);
            // Replacing the declaration retries with the new builder and
            // replaces the fallback, without releasing either scroll position.
            tree.update(root, scene(true)).unwrap();
            frame(&mut tree);
            assert_eq!(*reports.borrow(), ["Builder error!"]);
            assert!(tree.element_with_key(&0_u64.into()).is_some());
            assert!(!fallback_drawn(&mut tree));
            assert_eq!(horizontal.attachment_id(), Some(horizontal_lease));
            assert_eq!(vertical.attachment_id(), Some(vertical_lease));
            tree.verify_invariants().unwrap();
        },
    );
}

#[test]
fn the_only_cell_can_report_a_builder_failure_without_aborting_layout() {
    check(1);
}

#[test]
fn a_throwing_cell_and_a_missing_cell_do_not_hide_their_healthy_neighbor() {
    check(3);
}
