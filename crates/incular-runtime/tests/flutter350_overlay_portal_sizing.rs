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
                    let anchor_origin = Offset::new((n - 40.) / 2., (n - 40.) / 2.);
                    assert_eq!(
                        bounds(runtime, "anchor"),
                        Some(Rect::from_origin_size(
                            host.origin + anchor_origin,
                            square(40.)
                        )),
                        "{state:?}",
                    );
                    let tree = runtime.tree();
                    assert_eq!(
                        tree.render_needs_layout(tree.render_id(tree.root().unwrap()).unwrap()),
                        Some(false),
                        "{state:?}",
                    );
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

#[test]
fn a_transformed_manual_overlay_shares_paint_hit_and_anchor_coordinates() {
    verify_transformed_overlay_input(false, true);
}

#[test]
fn a_tight_ancestor_above_the_transform_blocks_overlay_hits_outside_it() {
    verify_transformed_overlay_input(true, true);
}

#[test]
fn a_manual_overlay_respects_its_hosts_untransformed_hit_path() {
    verify_transformed_overlay_input(false, false);
}

fn verify_transformed_overlay_input(tight_before_transform: bool, transform_hit_tests: bool) {
    use incular_core::{Color, InputEvent, Matrix4, PointerPhase, Transform as Affine};
    use incular_rendering::PaintCommand;
    use incular_widgets::{
        Align, Alignment, GestureDetector, HitTestBehavior, Positioned, Stack, Transform,
    };

    const BUTTON: Color = Color::rgba(41, 173, 103, 255);
    let projected = Rc::new(Cell::new(None));
    let last_tap = Rc::new(Cell::new(None));
    let portal = OverlayPortal::new(SizedBox::square(10.))
        .presentation(TransientPresentation::Overlay)
        .show(true)
        .overlay_child_paint_transform_builder({
            let (projected, last_tap) = (projected.clone(), last_tap.clone());
            move |_, layout, matrix| {
                projected.set(matrix.map(|matrix| (layout, matrix)));
                let last_tap = last_tap.clone();
                let button = GestureDetector::new(Widget::box_(Size::new(12., 10.), BUTTON))
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap_down(move |event| last_tap.set(Some(event.local_position)));
                Stack::new([Widget::from(
                    Positioned::new(Widget::from(button).with_key("matrix popup"))
                        .left(70.)
                        .top(72.),
                )])
                .into()
            }
        });
    let anchor = Transform::from_matrix4(Matrix4::translation(0., 0., 123.), portal).unwrap();
    let overlay = Overlay::wrap(SizedBox::square(100.).child(Center::new(anchor)));
    let child: Widget = if tight_before_transform {
        overlay
    } else {
        SizedBox::square(100.).child(overlay).into()
    };
    let transform = Transform::new(
        Affine::from_coefficients([2., 0., 0., 1.5, 20., 10.]),
        child,
    )
    .transform_hit_tests(transform_hit_tests);
    let child: Widget = if tight_before_transform {
        SizedBox::square(100.).child(transform).into()
    } else {
        transform.into()
    };
    let scene = Align::new(Alignment::TOP_LEFT, child);

    let mut runtime = Runtime::new(scene.into()).unwrap();
    let (list, _) = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let (info, matrix) = projected.get().unwrap();
    assert_eq!(info.overlay_size, square(100.));
    assert_eq!(
        info.anchor_rect,
        Rect::from_origin_size(Offset::new(45., 45.), square(10.)),
    );
    assert_eq!(matrix, Matrix4::translation(45., 45., 123.));

    let expected = Rect::from_origin_size(Offset::new(160., 118.), Size::new(24., 15.));
    assert_eq!(bounds(&runtime, "matrix popup"), Some(expected));
    let mut transforms = vec![Affine::IDENTITY];
    let mut found = Vec::new();
    for command in list.commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                transforms.push(transforms.last().unwrap().then(*transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::Rect { rect, color } if *color == BUTTON => {
                found.push(transforms.last().unwrap().transform_rect_bbox(*rect));
            }
            _ => {}
        }
    }
    assert_eq!(found, [expected]);
    let pointer = |runtime: &mut Runtime, at| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer {
                phase,
                position: at,
            });
        }
    };
    pointer(&mut runtime, Offset::new(72., 74.));
    assert_eq!(
        last_tap.replace(None),
        (!transform_hit_tests).then_some(Offset::new(2., 2.)),
        "hit at the untransformed position",
    );
    pointer(&mut runtime, Offset::new(164., 121.));
    assert_eq!(
        last_tap.get(),
        (transform_hit_tests && !tight_before_transform).then_some(Offset::new(2., 2.)),
        "hit at the painted position",
    );
}
