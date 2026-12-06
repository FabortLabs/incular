//! Recoverable item and divider build failures from scroll_view_test.dart.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{FlutterError, Size, time::Instant};
use incular_rendering::PaintCommand;
use incular_widgets::{ListView, SizedBox, Text, Widget, WidgetsApp, internal::WidgetTree};

const VALUES: [&str; 4] = ["ALPHA", "BETA", "GAMMA", "DELTA"];

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    tree.update_semantics();
}

fn painted_error_count(tree: &mut WidgetTree) -> usize {
    let background = if cfg!(debug_assertions) {
        0xf0900000
    } else {
        0xf0c0c0c0
    };
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .filter(
            |op| matches!(op, PaintCommand::Rect { color, .. } if color.to_argb32() == background),
        )
        .count()
}

fn verify_recovery(separator: bool) {
    let message = if separator {
        "separatorBuilder fail"
    } else {
        "itemBuilder fail"
    };
    let reports = Rc::new(RefCell::new(Vec::new()));
    let observed = reports.clone();
    FlutterError::with_error_handler(
        move |details| {
            observed
                .borrow_mut()
                .push(details.summary().as_str().to_owned())
        },
        || {
            let revision = Rc::new(Cell::new(0));
            let scene = Widget::stateful_builder(revision.clone(), {
                let revision = revision.clone();
                move |_| {
                    let failing = revision.get() != 0;
                    if separator {
                        ListView::separated(
                            VALUES.len(),
                            |index| Text::new(VALUES[index]),
                            move |index| {
                                assert!(!(failing && index == 0), "separatorBuilder fail");
                                SizedBox::shrink()
                            },
                        )
                        .into()
                    } else {
                        ListView::builder(VALUES.len(), move |index| {
                            assert!(!(failing && index == 0), "itemBuilder fail");
                            Text::new(VALUES[index])
                        })
                        .into()
                    }
                }
            });

            let mut tree = WidgetTree::new();
            tree.mount(WidgetsApp::new(scene).into()).unwrap();
            frame(&mut tree);
            let label_count = |tree: &WidgetTree, label: &str| {
                tree.semantics()
                    .iter()
                    .filter(|(_, node)| node.label.as_deref() == Some(label))
                    .count()
            };
            assert_eq!(painted_error_count(&mut tree), 0);
            assert!(reports.borrow().is_empty());
            for label in VALUES {
                assert_eq!(label_count(&tree, label), 1);
            }

            revision.set(1);
            frame(&mut tree);
            assert_eq!(*reports.borrow(), [message]);
            // Flutter checks for ErrorWidget, not a label in
            // semantics. The default unbounded error box can also move
            // later rows out of this viewport until the slot recovers.
            assert_eq!(painted_error_count(&mut tree), 1);
            assert_eq!(label_count(&tree, "ALPHA"), usize::from(separator));
            frame(&mut tree);
            assert_eq!(
                *reports.borrow(),
                [message],
                "cache does not replay the failure"
            );
            assert_eq!(painted_error_count(&mut tree), 1);

            revision.set(0);
            frame(&mut tree);
            assert_eq!(painted_error_count(&mut tree), 0);
            assert_eq!(*reports.borrow(), [message]);
            for label in VALUES {
                assert_eq!(label_count(&tree, label), 1);
            }
        },
    );
}

#[test]
fn a_throwing_item_builder_reports_and_replaces_only_its_own_row() {
    verify_recovery(false);
}

#[test]
fn a_throwing_separator_builder_reports_and_replaces_only_its_own_slot() {
    verify_recovery(true);
}
