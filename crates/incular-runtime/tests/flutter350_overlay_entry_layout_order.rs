//! Deferred overlay layout across retained entry order and ownership changes.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_navigation::{Overlay, OverlayEntry, OverlayInsertPosition};
use incular_runtime::Runtime;
use incular_widgets::{
    Align, Alignment, GlobalKey, OverlayPortal, OverlayPortalController, SizedBox,
    TransientPresentation, Widget,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert!(!runtime.frame_requested());
    let tree = runtime.tree();
    for element in [
        tree.root(),
        tree.element_with_key(&"layout-order anchor".into()),
        tree.element_with_key(&"layout-order popup".into()),
    ] {
        let id = tree
            .render_id(element.expect("fixture stays attached"))
            .unwrap();
        assert_eq!(tree.render_needs_layout(id), Some(false));
    }
}

fn deeply_nested(mut child: Widget) -> Widget {
    child = Align::new(Alignment::TOP_LEFT, child).into();
    for _ in 0..50 {
        child = SizedBox::square(50.).child(child).into();
    }
    child
}

fn anchor(revision: Rc<Cell<u64>>, measured: Rc<Cell<u64>>) -> Widget {
    let clock = revision.clone();
    Widget::stateful_layout_builder(revision, move |_, _| {
        measured.set(clock.get());
        SizedBox::square(12. + clock.get() as f32).into()
    })
    .with_key("layout-order anchor")
}

fn portal(
    controller: &OverlayPortalController,
    key: GlobalKey,
    anchor: Widget,
    popup: Widget,
) -> Widget {
    Widget::from(
        OverlayPortal::new(anchor)
            .presentation(TransientPresentation::Overlay)
            .controller(controller.clone())
            .overlay_child_builder(move |_| popup.clone()),
    )
    .with_key(key)
}

/// overlay_portal_test.dart:2022. Both branches dirty independently;
/// only the existing entries are rearranged, not recreated.
#[test]
fn shuffling_entries_keeps_anchor_layout_ahead_of_its_dirty_popup() {
    let controller = OverlayPortalController::new();
    controller.show();
    let anchor_revision = Rc::new(Cell::new(0));
    let popup_revision = Rc::new(Cell::new(0));
    let measured = Rc::new(Cell::new(u64::MAX));
    let observed = Rc::new(RefCell::new(Vec::new()));
    let popup = Widget::stateful_layout_builder(popup_revision.clone(), {
        let (observed, measured) = (observed.clone(), measured.clone());
        move |_, constraints| {
            assert_eq!(constraints, Constraints::tight(Size::new(800., 600.)));
            observed.borrow_mut().push(measured.get());
            SizedBox::shrink().into()
        }
    })
    .with_key("layout-order popup");
    let live = OverlayEntry::new(deeply_nested(portal(
        &controller,
        GlobalKey::new(),
        anchor(anchor_revision.clone(), measured),
        popup,
    )));
    let b = OverlayEntry::new(SizedBox::shrink());
    let c = OverlayEntry::new(SizedBox::shrink());
    let overlay = Overlay::new();
    for entry in [&live, &b, &c] {
        overlay.insert(entry.clone());
    }
    let mut runtime = Runtime::new(overlay.host()).unwrap();
    frame(&mut runtime);
    let node = runtime
        .tree()
        .element_with_key(&"layout-order anchor".into())
        .unwrap();
    assert_eq!(*observed.borrow(), [0]);

    anchor_revision.set(1);
    popup_revision.set(1);
    assert!(
        overlay
            .try_rearrange(
                [c.clone(), b.clone(), live.clone()],
                OverlayInsertPosition::Top,
            )
            .unwrap()
    );
    frame(&mut runtime);
    assert_eq!(*observed.borrow(), [0, 1]);
    assert_eq!(
        runtime
            .tree()
            .element_with_key(&"layout-order anchor".into()),
        Some(node)
    );
    frame(&mut runtime);
    assert_eq!(*observed.borrow(), [0, 1]);
}

/// overlay_portal_test.dart:2105. The same keyed anchor moves from the
/// 50-level branch to a shallow third entry before either popup can lay out.
#[test]
fn a_reparented_entry_lays_out_the_popup_only_in_its_new_branch() {
    let controller = OverlayPortalController::new();
    controller.show();
    let key = GlobalKey::new();
    let anchor_revision = Rc::new(Cell::new(0));
    let content_revision = Rc::new(Cell::new(0));
    let popup_revision = Rc::new(Cell::new(0));
    let moved = Rc::new(Cell::new(false));
    let measured = Rc::new(Cell::new(u64::MAX));
    let observed = Rc::new(RefCell::new(Vec::new()));
    let anchor = anchor(anchor_revision.clone(), measured.clone());

    let branch = |second: bool| {
        let (moved, measured, observed, anchor, controller, popup_revision) = (
            moved.clone(),
            measured.clone(),
            observed.clone(),
            anchor.clone(),
            controller.clone(),
            popup_revision.clone(),
        );
        Widget::stateful_builder(content_revision.clone(), move |_| {
            if second != moved.get() {
                return SizedBox::shrink().into();
            }
            let (measured, observed) = (measured.clone(), observed.clone());
            let popup =
                Widget::stateful_layout_builder(popup_revision.clone(), move |_, constraints| {
                    assert_eq!(constraints, Constraints::tight(Size::new(800., 600.)));
                    observed.borrow_mut().push((second, measured.get()));
                    SizedBox::shrink().into()
                })
                .with_key("layout-order popup");
            portal(&controller, key, anchor.clone(), popup)
        })
    };
    let overlay = Overlay::new();
    overlay.insert(OverlayEntry::new(deeply_nested(branch(false))));
    overlay.insert(OverlayEntry::new(SizedBox::shrink()));
    overlay.insert(OverlayEntry::new(branch(true)));
    let mut runtime = Runtime::new(overlay.host()).unwrap();
    frame(&mut runtime);
    let node = runtime
        .tree()
        .element_with_key(&"layout-order anchor".into())
        .unwrap();
    assert_eq!(*observed.borrow(), [(false, 0)]);

    anchor_revision.set(1);
    popup_revision.set(1);
    moved.set(true);
    content_revision.set(1);
    frame(&mut runtime);
    assert_eq!(*observed.borrow(), [(false, 0), (true, 1)]);
    assert_eq!(
        runtime
            .tree()
            .element_with_key(&"layout-order anchor".into()),
        Some(node)
    );
    frame(&mut runtime);
    assert_eq!(*observed.borrow(), [(false, 0), (true, 1)]);
}

/// overlay_portal_test.dart:1850. Remove the actual first entry rather
/// than supplying new initial entries to an already mounted overlay.
#[test]
fn a_controller_can_attach_to_a_new_manual_entry_after_deactivation() {
    let controller = OverlayPortalController::new();
    let overlay = Overlay::new();
    let entry = |anchor, content| {
        OverlayEntry::new(
            OverlayPortal::new(Widget::from(SizedBox::square(12.)).with_key(anchor))
                .presentation(TransientPresentation::Overlay)
                .controller(controller.clone())
                .overlay_child(Widget::from(SizedBox::shrink()).with_key(content)),
        )
    };
    let first = overlay.insert(entry("former anchor", "former popup"));
    let mut runtime = Runtime::new(overlay.host()).unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    let exists = |runtime: &Runtime, key: &'static str| {
        runtime.tree().element_with_key(&key.into()).is_some()
    };
    runtime.run_frame(bounds).unwrap();
    assert!(exists(&runtime, "former anchor"));
    assert!(!controller.is_showing());

    assert!(overlay.remove(first).is_some());
    overlay.insert(entry("replacement anchor", "replacement popup"));
    runtime.run_frame(bounds).unwrap();
    assert!(!exists(&runtime, "former anchor"));
    assert!(exists(&runtime, "replacement anchor"));
    assert!(!controller.is_showing());
    assert!(runtime.transient_surfaces().is_empty());
    assert!(!runtime.frame_requested());

    controller.show();
    runtime.run_frame(bounds).unwrap();
    assert!(!exists(&runtime, "former popup"));
    assert!(exists(&runtime, "replacement popup"));
    assert_eq!(runtime.transient_surfaces().len(), 1);
}

/// overlay_portal_test.dart:3493. Independently dirty the popup and
/// recreate its declaration's wrapper underneath a LayoutBuilder.
#[test]
fn a_dirty_popup_survives_reinflating_its_wrapper_during_layout() {
    use incular_widgets::LayoutBuilder;

    let controller = OverlayPortalController::new();
    controller.show();
    let layout_revision = Rc::new(Cell::new(0));
    let subtree_revision = Rc::new(Cell::new(0));
    let builds = Rc::new(RefCell::new(Vec::new()));
    let wrapper_key = Rc::new(Cell::new(None));
    let popup = Widget::stateful_layout_builder(layout_revision.clone(), {
        let (revision, builds) = (layout_revision.clone(), builds.clone());
        move |_, constraints| {
            assert_eq!(constraints, Constraints::tight(Size::new(800., 600.)));
            builds.borrow_mut().push(revision.get());
            SizedBox::shrink().into()
        }
    })
    .with_key("layout-order popup");
    let content = portal(
        &controller,
        GlobalKey::new(),
        Widget::from(SizedBox::square(20.)).with_key("layout-order anchor"),
        popup,
    );
    let subtree = Widget::stateful_builder(subtree_revision.clone(), {
        let wrapper_key = wrapper_key.clone();
        move |_| {
            let key = GlobalKey::new();
            wrapper_key.set(Some(key));
            incular_widgets::KeyedSubtree::new(key, content.clone()).into()
        }
    });
    let overlay = Overlay::new();
    overlay.insert(OverlayEntry::new(LayoutBuilder::new(move |_, _| {
        subtree.clone()
    })));
    let mut runtime = Runtime::new(overlay.host()).unwrap();
    frame(&mut runtime);
    assert_eq!(*builds.borrow(), [0]);
    let old_wrapper = wrapper_key.get().unwrap();
    let anchor = runtime
        .tree()
        .element_with_key(&"layout-order anchor".into())
        .unwrap();
    let popup = runtime
        .tree()
        .element_with_key(&"layout-order popup".into())
        .unwrap();

    layout_revision.set(1);
    subtree_revision.set(1);
    frame(&mut runtime);
    let new_wrapper = wrapper_key.get().unwrap();
    assert_ne!(old_wrapper, new_wrapper);
    assert!(
        runtime
            .tree()
            .element_with_key(&old_wrapper.into())
            .is_none()
    );
    assert_eq!(
        runtime
            .tree()
            .element_with_key(&"layout-order anchor".into()),
        Some(anchor)
    );
    assert_eq!(
        runtime
            .tree()
            .element_with_key(&"layout-order popup".into()),
        Some(popup)
    );
    assert_eq!(*builds.borrow(), [0, 1]);
    assert_eq!(runtime.transient_surfaces().len(), 1);
    frame(&mut runtime);
    assert_eq!(*builds.borrow(), [0, 1]);
}
