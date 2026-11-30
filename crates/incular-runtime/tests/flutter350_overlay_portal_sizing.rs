//! Neutral OverlayPortal sizing against the pinned Flutter reference.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{Offset, Rect, Size};
use incular_navigation::{Overlay, OverlayEntry};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Clip, Directionality, OverlayChildLayoutInfo, OverlayPortal, OverlayPortalController,
    SizedBox, TextDirection, TransientPresentation, UnconstrainedBox, Widget,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn bounds(runtime: &Runtime, key: &'static str) -> Option<Rect> {
    let tree = runtime.tree();
    tree.element_with_key(&key.into())
        .and_then(|element| tree.element_bounds(element))
}

fn square(extent: f32) -> Size {
    Size::new(extent, extent)
}

/// overlay_portal_test.dart:626
#[test]
fn an_eligible_portal_anchor_sizes_its_unbounded_overlay() {
    let overlay = Overlay::new();
    let controller = OverlayPortalController::new();
    let portal = OverlayPortal::new(SizedBox::square(40.))
        .controller(controller.clone())
        .presentation(TransientPresentation::Overlay)
        .overlay_child_builder(|_| SizedBox::shrink().into());
    let entry = OverlayEntry::new(portal);
    entry.set_can_size_overlay(true);
    overlay.insert(entry);
    let scene = Directionality::new(
        TextDirection::Ltr,
        UnconstrainedBox::new(overlay.host().with_key("overlay")),
    );
    controller.show();
    let mut runtime = Runtime::new(scene.into()).unwrap();
    frame(&mut runtime);
    assert_eq!(bounds(&runtime, "overlay").unwrap().size, square(40.));
}

/// The eight concrete registrations generated at overlay_portal_test.dart:668.
#[test]
#[ignore = "known gap: manual Overlay portals still use the whole view or anchor-sized placement"]
fn open_portals_follow_their_shrink_wrapped_overlay_on_resize_and_reopen() {
    for bounded in [false, true] {
        for layout_builder in [false, true] {
            for tight_anchor in [false, true] {
                let state = (bounded, layout_builder, tight_anchor);
                let controller = OverlayPortalController::new();
                let extent = Rc::new(Cell::new(100.));
                let revision = Rc::new(Cell::new(0));
                let observed = Rc::new(RefCell::new(None::<OverlayChildLayoutInfo>));
                let popup = Widget::from(SizedBox::shrink()).with_key("popup");
                let portal =
                    OverlayPortal::new(Widget::from(SizedBox::square(40.)).with_key("anchor"))
                        .controller(controller.clone())
                        .presentation(TransientPresentation::Overlay);
                let portal: Widget = if layout_builder {
                    portal
                        .overlay_child_layout_builder({
                            let observed = observed.clone();
                            move |_, info| {
                                *observed.borrow_mut() = Some(info);
                                popup.clone()
                            }
                        })
                        .into()
                } else {
                    portal.overlay_child_builder(move |_| popup.clone()).into()
                };
                let portal = if tight_anchor {
                    SizedBox::square(40.).child(portal).into()
                } else {
                    portal
                };
                let entry_child = Widget::stateful_builder(revision.clone(), {
                    let extent = extent.clone();
                    move |_| {
                        SizedBox::square(extent.get())
                            .child(Center::new(portal.clone()))
                            .into()
                    }
                });
                let entry = OverlayEntry::new(entry_child);
                entry.set_can_size_overlay(true);
                let overlay = Overlay::new();
                overlay.insert(entry);
                let host = overlay
                    .host_with_sizing(Clip::HardEdge, bounded)
                    .with_key("overlay");
                let scene: Widget = if bounded {
                    Center::new(host).into()
                } else {
                    UnconstrainedBox::new(host).into()
                };
                let mut runtime =
                    Runtime::new(Directionality::new(TextDirection::Ltr, scene).into()).unwrap();
                let assert_visible = |runtime: &Runtime, n, visible: bool| {
                    let host = bounds(runtime, "overlay").expect("host");
                    assert_eq!(host.size, square(n), "{state:?}");
                    assert_eq!(
                        bounds(runtime, "popup"),
                        visible.then_some(host),
                        "{state:?}"
                    );
                    if layout_builder && visible {
                        let layout = observed.borrow().expect("popup info");
                        assert_eq!(layout.overlay_size, square(n), "{state:?}");
                        assert_eq!(
                            layout.anchor_rect,
                            Rect::from_origin_size(
                                Offset::new((n - 40.) / 2., (n - 40.) / 2.),
                                square(40.)
                            ),
                            "{state:?}",
                        );
                    }
                };

                frame(&mut runtime);
                assert_visible(&runtime, 100., false);
                controller.show();
                frame(&mut runtime);
                assert_visible(&runtime, 100., true);
                extent.set(200.);
                revision.set(1);
                frame(&mut runtime);
                assert_visible(&runtime, 200., true);
                controller.hide();
                frame(&mut runtime);
                assert_visible(&runtime, 200., false);
                controller.show();
                frame(&mut runtime);
                assert_visible(&runtime, 200., true);
            }
        }
    }
}
