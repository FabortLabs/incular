//! Mounted compositor ancestry checks for manual OverlayPortal targets.

use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_navigation::Overlay;
use incular_rendering::{LayerId, LayerTree};
use incular_runtime::Runtime;
use incular_widgets::{
    GlobalKey, OverlayPortal, OverlayPortalController, RepaintBoundary, SizedBox,
    TransientPresentation, Widget, internal::WidgetTree,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert!(!runtime.frame_requested());
}

fn boundary(tree: &WidgetTree, key: impl Into<incular_widgets::internal::Key>) -> LayerId {
    let element = tree
        .element_with_key(&key.into())
        .expect("mounted boundary");
    tree.render_compositing_layer(element)
        .expect("live boundary layer")
}

fn paints_within(scene: &LayerTree, ancestor: LayerId, target: LayerId) -> bool {
    let mut pending = vec![ancestor];
    while let Some(layer) = pending.pop() {
        if layer == target {
            return true;
        }
        if let Some((_, children)) = scene.layer(layer) {
            pending.extend(children.iter().copied());
        }
    }
    false
}

fn portal(controller: &OverlayPortalController, root: bool) -> Widget {
    OverlayPortal::new(Widget::from(SizedBox::square(20.)).with_key("anchor"))
        .presentation(TransientPresentation::Overlay)
        .controller(controller.clone())
        .root_overlay(root)
        .overlay_child_builder(|_| {
            Widget::from(RepaintBoundary::new(Widget::box_(
                Size::new(20., 20.),
                Color::from_argb32(0xff761a74),
            )))
            .with_key("popup boundary")
        })
        .into()
}

fn painted_host(content: impl Into<Widget>) -> Widget {
    RepaintBoundary::new(Overlay::wrap(content)).into()
}

/// overlay_portal_test.dart:1661. Replacing the nearest manual Overlay
/// changes the selected paint ancestor, even though the declaration moves.
#[test]
fn a_popup_rebinds_to_the_replacement_manual_overlay() {
    let controller = OverlayPortalController::new();
    let declaration_key = GlobalKey::new();
    let declaration = Widget::from(SizedBox::square(100.).child(portal(&controller, false)))
        .with_key(declaration_key);
    let former = painted_host(declaration.clone()).with_key("former host");
    let replacement = painted_host(declaration).with_key("replacement host");
    let swapped = Rc::new(Cell::new(false));
    let revision = Rc::new(Cell::new(0));
    let scene = Widget::stateful_builder(revision.clone(), {
        let swapped = swapped.clone();
        move |_| {
            if swapped.get() {
                replacement.clone()
            } else {
                former.clone()
            }
        }
    });
    let mut runtime = Runtime::new(scene).unwrap();
    frame(&mut runtime);
    controller.show();
    frame(&mut runtime);
    let tree = runtime.tree();
    let anchor = tree.element_with_key(&"anchor".into()).unwrap();
    let former = boundary(tree, "former host");
    assert!(paints_within(
        tree.compositor_layers(),
        former,
        boundary(tree, "popup boundary")
    ));

    swapped.set(true);
    revision.set(1);
    frame(&mut runtime);
    let tree = runtime.tree();
    let successor = boundary(tree, "replacement host");
    let popup = boundary(tree, "popup boundary");
    assert_ne!(successor, former);
    assert_eq!(tree.element_with_key(&"anchor".into()), Some(anchor));
    assert!(controller.is_showing());
    assert!(paints_within(tree.compositor_layers(), successor, popup));
    assert!(!paints_within(tree.compositor_layers(), former, popup));
    assert_eq!(runtime.transient_surfaces().len(), 1);
}

/// overlay_portal_test.dart:1720. Adding a new ancestor retargets
/// paint to the new root without remounting the previous root or anchor.
#[test]
fn adding_an_outer_manual_overlay_retargets_a_root_popup() {
    let controller = OverlayPortalController::new();
    controller.show();
    let prior_key = GlobalKey::new();
    let inner = painted_host(portal(&controller, true)).with_key("inner host");
    let old_root = painted_host(inner).with_key(prior_key);
    let new_root = painted_host(old_root.clone()).with_key("new root");
    let inserted = Rc::new(Cell::new(false));
    let revision = Rc::new(Cell::new(0));
    let scene = Widget::stateful_builder(revision.clone(), {
        let inserted = inserted.clone();
        move |_| {
            if inserted.get() {
                new_root.clone()
            } else {
                old_root.clone()
            }
        }
    });
    let mut runtime = Runtime::new(scene).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    let old = boundary(tree, prior_key);
    let inner = boundary(tree, "inner host");
    let first = boundary(tree, "popup boundary");
    let anchor = tree.element_with_key(&"anchor".into()).unwrap();
    assert!(paints_within(tree.compositor_layers(), old, first));
    assert!(!paints_within(tree.compositor_layers(), inner, first));

    inserted.set(true);
    revision.set(1);
    frame(&mut runtime);
    let tree = runtime.tree();
    let outer = boundary(tree, "new root");
    let popup = boundary(tree, "popup boundary");
    assert_ne!(outer, old);
    assert_eq!(boundary(tree, prior_key), old);
    assert_eq!(boundary(tree, "inner host"), inner);
    assert_eq!(tree.element_with_key(&"anchor".into()), Some(anchor));
    assert!(paints_within(tree.compositor_layers(), outer, popup));
    assert!(!paints_within(tree.compositor_layers(), old, popup));
    assert!(!paints_within(tree.compositor_layers(), inner, popup));
    assert_eq!(runtime.transient_surfaces().len(), 1);
}

/// overlay_portal_test.dart:1554. Count actual compositor ancestors of the
/// mounted popup, across three nested painted manual overlay hosts.
#[test]
fn a_portal_can_leave_the_nearest_overlay_and_paint_under_the_root() {
    use std::cell::RefCell;

    use incular_navigation::OverlayEntry;
    use incular_widgets::{LayoutBuilder, SizedBox};

    let root_selected = Rc::new(Cell::new(false));
    let revision = Rc::new(Cell::new(0));
    let base_layouts = Rc::new(Cell::new(0));
    let popup_layouts = Rc::new(RefCell::new(Vec::new()));
    let controller = OverlayPortalController::new();
    controller.show();
    let base = LayoutBuilder::new({
        let layouts = base_layouts.clone();
        move |_, _| {
            layouts.set(layouts.get() + 1);
            SizedBox::shrink().into()
        }
    });
    let popup = Widget::stateful_builder(revision.clone(), {
        let (root, layouts) = (root_selected.clone(), popup_layouts.clone());
        move |_| {
            let layouts = layouts.clone();
            OverlayPortal::new(Widget::from(SizedBox::square(20.)).with_key("anchor"))
                .presentation(TransientPresentation::Overlay)
                .controller(controller.clone())
                .root_overlay(root.get())
                .overlay_child_builder(move |_| {
                    let layouts = layouts.clone();
                    LayoutBuilder::new(move |_, constraints| {
                        layouts.borrow_mut().push(constraints.biggest());
                        Widget::from(RepaintBoundary::new(Widget::box_(
                            Size::new(1., 1.),
                            Color::WHITE,
                        )))
                        .with_key("popup boundary")
                    })
                    .into()
                })
                .into()
        }
    });
    let nearest = Overlay::new();
    nearest.insert(OverlayEntry::new(base));
    nearest.insert(OverlayEntry::new(popup));
    let local = Widget::from(RepaintBoundary::new(nearest.host())).with_key("nearest");
    let middle = painted_host(local).with_key("middle");
    let outer = painted_host(middle).with_key("outer");
    let mut runtime = Runtime::new(outer).unwrap();
    let ancestors = |runtime: &Runtime| {
        let tree = runtime.tree();
        let popup = boundary(tree, "popup boundary");
        ["outer", "middle", "nearest"]
            .map(|key| paints_within(tree.compositor_layers(), boundary(tree, key), popup))
    };
    frame(&mut runtime);
    assert_eq!(ancestors(&runtime), [true, true, true]);
    assert_eq!(base_layouts.get(), 1);
    let full = Size::new(800., 600.);
    assert_eq!(*popup_layouts.borrow(), [full]);
    let anchor = runtime.tree().element_with_key(&"anchor".into()).unwrap();

    root_selected.set(true);
    revision.set(1);
    frame(&mut runtime);
    assert_eq!(ancestors(&runtime), [true, false, false]);
    assert_eq!(base_layouts.get(), 1);
    assert_eq!(*popup_layouts.borrow(), [full, full]);
    assert_eq!(
        runtime.tree().element_with_key(&"anchor".into()),
        Some(anchor)
    );
}
