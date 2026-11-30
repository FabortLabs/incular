//! Recoverable item and divider build failures from scroll_view_test.dart.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{FlutterError, Size, time::Instant};
use incular_widgets::{ListView, SizedBox, Text, Widget, WidgetsApp, internal::WidgetTree};

const VALUES: [&str; 4] = ["ALPHA", "BETA", "GAMMA", "DELTA"];

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    tree.update_semantics();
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
            let error = format!("Error: {message}");
            assert_eq!(label_count(&tree, &error), 0);
            assert!(reports.borrow().is_empty());
            for label in VALUES {
                assert_eq!(label_count(&tree, label), 1);
            }

            revision.set(1);
            frame(&mut tree);
            assert_eq!(*reports.borrow(), [message]);
            assert_eq!(label_count(&tree, &error), 1);
            for label in VALUES {
                assert_eq!(
                    label_count(&tree, label),
                    usize::from(separator || label != "ALPHA"),
                );
            }
            frame(&mut tree);
            assert_eq!(
                *reports.borrow(),
                [message],
                "cache does not replay the failure"
            );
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
