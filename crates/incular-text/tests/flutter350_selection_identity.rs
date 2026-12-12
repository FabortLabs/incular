use std::{cell::RefCell, collections::HashSet, rc::Rc};

use TextAffinity::{Downstream, Upstream};
use incular_text::{FlutterTextSelection, TextAffinity, TextEditingController, TextSelection};

#[test]
fn every_invalid_flutter_selection_is_one_equivalence_class() {
    let first = FlutterTextSelection {
        is_directional: true,
        ..FlutterTextSelection::new(-1, 0)
    };
    let second = FlutterTextSelection {
        affinity: Upstream,
        ..FlutterTextSelection::new(123, -1)
    };
    assert!(!first.is_valid() && !second.is_valid());
    assert_eq!(first, second);
    assert_eq!(HashSet::from([first, second]).len(), 1);
    assert_ne!(first, FlutterTextSelection::new(0, 0));
}

#[test]
fn noncollapsed_affinity_does_not_change_equality_or_hash() {
    let downstream = FlutterTextSelection::new(1, 2);
    let upstream = FlutterTextSelection {
        affinity: Upstream,
        ..downstream
    };
    assert_eq!(downstream, upstream);
    assert_eq!(HashSet::from([downstream, upstream]).len(), 1);
    assert_ne!(downstream, FlutterTextSelection::new(2, 1));
    assert_ne!(
        downstream,
        FlutterTextSelection {
            is_directional: true,
            ..upstream
        }
    );
    let collapsed = FlutterTextSelection::new(2, 2);
    assert_ne!(
        collapsed,
        FlutterTextSelection {
            affinity: Upstream,
            ..collapsed
        }
    );
}

#[test]
fn collapsed_affinity_notifies_before_observers_read_the_visual_caret() {
    let controller = TextEditingController::with_text("aب");
    controller.set_selection(TextSelection::collapsed(1));
    let observed = Rc::new(RefCell::new(Vec::new()));
    let observer = controller.observe({
        let controller = controller.clone();
        let observed = observed.clone();
        move |value| {
            observed
                .borrow_mut()
                .push((value.selection, controller.caret_affinity()))
        }
    });
    let before = controller.revisions();
    controller.set_selection_with_affinity(TextSelection::collapsed(1), Upstream);
    assert_eq!(observed.take(), [(TextSelection::collapsed(1), Upstream)]);
    assert_eq!(controller.revisions(), (before.0, before.1 + 1));

    controller.set_selection_with_affinity(TextSelection::new(0, 1), Upstream);
    assert_eq!(observed.take(), [(TextSelection::new(0, 1), Upstream)]);
    let before = controller.revisions();
    controller.set_selection_with_affinity(TextSelection::new(0, 1), Downstream);
    assert_eq!(controller.revisions(), before);
    assert!(observed.borrow().is_empty());

    controller.apply_autofill_value(controller.value(), true, Downstream, false);
    assert_eq!(controller.revisions(), before);
    assert!(observed.borrow().is_empty());
    drop(observer);
}

#[test]
fn raw_utf16_range_changes_notify_even_when_native_projection_is_unchanged() {
    let controller = TextEditingController::with_text("a👨z");
    let observed = Rc::new(RefCell::new(Vec::new()));
    let _observer = controller.observe({
        let controller = controller.clone();
        let observed = observed.clone();
        move |value| {
            let raw = controller.flutter_selection();
            observed
                .borrow_mut()
                .push((raw.base_offset, raw.extent_offset, value.selection));
        }
    });
    let native = TextSelection::new(1, 5);
    assert!(controller.set_flutter_selection_utf16(FlutterTextSelection::new(1, 2)));
    assert!(controller.set_flutter_selection_utf16(FlutterTextSelection::new(1, 3)));
    let before = controller.revisions();
    assert!(!controller.set_flutter_selection_utf16(FlutterTextSelection::new(2, 5)));
    assert!(!controller.set_flutter_selection_utf16(FlutterTextSelection::new(-1, 1)));
    assert_eq!(controller.revisions(), before);
    assert_eq!(observed.take(), [(1, 2, native), (1, 3, native)]);

    let reversed = FlutterTextSelection {
        is_directional: true,
        ..FlutterTextSelection::new(2, 1)
    };
    assert!(controller.set_flutter_selection_utf16(reversed));
    assert_eq!(controller.flutter_selection(), reversed);
    assert_eq!(controller.projected_flutter_selection(), Some((2, 1)));
    controller.set_selection(TextSelection::collapsed(5));
    assert_eq!(controller.projected_flutter_selection(), None);
    let raw = controller.flutter_selection();
    assert_eq!((raw.base_offset, raw.extent_offset), (3, 3));
    assert!(controller.set_flutter_selection_utf16(FlutterTextSelection::new(-1, -1)));
    assert_eq!(controller.selection_if_set(), None);
}
