//! Real layout calls when a retained box changes OverlayPortal roles.

use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Offset, Size};
use incular_navigation::{Overlay, OverlayEntry};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomSingleChildLayout, GlobalKey, OverlayPortal, OverlayPortalController,
    SingleChildLayoutDelegate, SizedBox, TransientPresentation, Widget,
};

struct Counter(Rc<Cell<u8>>);

impl SingleChildLayoutDelegate for Counter {
    fn get_position_for_child(&self, _: Size, _: Size) -> Offset {
        self.0.set(self.0.get() + 1);
        Offset::ZERO
    }

    fn should_relayout(&self, old: &Self) -> bool {
        !Rc::ptr_eq(&self.0, &old.0)
    }
}

#[derive(Clone, Copy)]
enum Swap {
    BaseAndPopup,
    TwoPopups,
    AnchorAndPopup,
}

fn cases(swap: Swap, layout_builder: bool) {
    let swapped = Rc::new(Cell::new(false));
    let revision = Rc::new(Cell::new(0));
    let counts = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
    let keys = [GlobalKey::new(), GlobalKey::new()];
    let children = std::array::from_fn::<_, 2, _>(|index| {
        Widget::from(CustomSingleChildLayout::new(
            Counter(counts[index].clone()),
            SizedBox::shrink(),
        ))
        .with_key(keys[index])
    });
    let describe = |index: usize| {
        let (children, swapped) = (children.clone(), swapped.clone());
        move || children[index ^ usize::from(swapped.get())].clone()
    };
    let descriptions = [describe(0), describe(1)];
    let controller = || {
        let controller = OverlayPortalController::new();
        controller.show();
        controller
    };
    let for_popup = |anchor: Option<usize>, overlay_index: usize| {
        let controller = controller();
        let descriptions = descriptions.clone();
        let build = move || {
            let regular = anchor.map_or_else(|| SizedBox::shrink().into(), |i| descriptions[i]());
            OverlayPortal::new(regular)
                .presentation(TransientPresentation::Overlay)
                .controller(controller.clone())
                .overlay_child(descriptions[overlay_index]())
                .into()
        };
        if layout_builder {
            Widget::stateful_layout_builder(revision.clone(), move |_, _| build())
        } else {
            Widget::stateful_builder(revision.clone(), move |_| build())
        }
    };

    let overlay = Overlay::new();
    match swap {
        Swap::BaseAndPopup => {
            let describe = descriptions[0].clone();
            overlay.insert(OverlayEntry::new(Widget::stateful_builder(
                revision.clone(),
                move |_| describe(),
            )));
            overlay.insert(OverlayEntry::new(for_popup(None, 1)));
        }
        Swap::TwoPopups => {
            overlay.insert(OverlayEntry::new(for_popup(None, 0)));
            overlay.insert(OverlayEntry::new(for_popup(None, 1)));
        }
        Swap::AnchorAndPopup => {
            overlay.insert(OverlayEntry::new(for_popup(Some(0), 1)));
        }
    }
    let mut runtime = Runtime::new(overlay.host()).unwrap();
    let frame = |runtime: &mut Runtime| {
        runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        assert!(!runtime.frame_requested());
    };
    let identity = |runtime: &Runtime| {
        keys.map(|key| {
            runtime
                .tree()
                .element_with_key(&key.into())
                .expect("mounted swapped child")
        })
    };

    frame(&mut runtime);
    let ids = identity(&runtime);
    assert_eq!(counts.each_ref().map(|count| count.get()), [1, 1]);
    for (state, count) in [(true, 2), (false, 3)] {
        swapped.set(state);
        revision.set(revision.get() + 1);
        frame(&mut runtime);
        assert_eq!(identity(&runtime), ids);
        assert_eq!(counts.each_ref().map(|c| c.get()), [count, count]);
    }
    frame(&mut runtime);
    assert_eq!(counts.each_ref().map(|count| count.get()), [3, 3]);
}

// overlay_portal_test.dart:2464
#[test]
fn an_entry_and_a_popup_swap_retained_boxes() {
    cases(Swap::BaseAndPopup, false);
}

// overlay_portal_test.dart:2525
#[test]
fn an_entry_and_a_layout_built_popup_swap_retained_boxes() {
    cases(Swap::BaseAndPopup, true);
}

// overlay_portal_test.dart:2591
#[test]
fn two_popups_swap_retained_boxes() {
    cases(Swap::TwoPopups, false);
}

// overlay_portal_test.dart:2657
#[test]
fn two_layout_built_popups_swap_retained_boxes() {
    cases(Swap::TwoPopups, true);
}

// overlay_portal_test.dart:2732
#[test]
fn a_portals_anchor_and_popup_swap_retained_boxes() {
    cases(Swap::AnchorAndPopup, false);
}

// overlay_portal_test.dart:2781
#[test]
fn a_layout_built_portal_swaps_its_anchor_and_popup() {
    cases(Swap::AnchorAndPopup, true);
}
