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
        .overlay_child_layout_builder({
            let (projected, last_tap) = (projected.clone(), last_tap.clone());
            move |_, layout| {
                projected.set(Some((layout, layout.child_paint_transform)));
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
    for command in list.expanded().commands() {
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

/// overlay_portal_test.dart:1462. The nested overlays share a resizing
/// entry; both settle before the ordinary popup receives new constraints.
#[test]
fn nested_overlay_constraint_changes_only_lay_out_each_branch_once() {
    use incular_widgets::{LayoutBuilder, Stack, StackFit};

    let dimensions = Rc::new(Cell::new(100.));
    let revision = Rc::new(Cell::new(0));
    let seen_base = Rc::new(RefCell::new(Vec::new()));
    let seen_popup = Rc::new(RefCell::new(Vec::new()));
    let controller = OverlayPortalController::new();
    controller.show();
    let base = LayoutBuilder::new({
        let seen = seen_base.clone();
        move |_, constraints| {
            seen.borrow_mut().push(constraints.biggest());
            SizedBox::shrink().into()
        }
    });
    let portal = OverlayPortal::new(Widget::from(SizedBox::square(50.)).with_key("resize anchor"))
        .presentation(TransientPresentation::Overlay)
        .controller(controller)
        .overlay_child_builder({
            let seen = seen_popup.clone();
            move |_| {
                let seen = seen.clone();
                Widget::from(LayoutBuilder::new(move |_, constraints| {
                    seen.borrow_mut().push(constraints.biggest());
                    SizedBox::shrink().into()
                }))
                .with_key("resize popup")
            }
        });
    let entries =
        Stack::new([Widget::from(base), Widget::from(Center::new(portal))]).fit(StackFit::Expand);
    let inner = Overlay::wrap(entries).with_key("inner overlay");
    let outer = Overlay::wrap(inner).with_key("outer overlay");
    let root = Widget::stateful_builder(revision.clone(), {
        let dimensions = dimensions.clone();
        move |_| Center::new(SizedBox::square(dimensions.get()).child(outer.clone())).into()
    });
    let mut runtime = Runtime::new(root).unwrap();
    let assert_geometry = |runtime: &Runtime, side| {
        let inner = bounds(runtime, "inner overlay").unwrap();
        assert_eq!(inner.size, square(side));
        assert_eq!(bounds(runtime, "outer overlay"), Some(inner));
        assert_eq!(bounds(runtime, "resize popup"), Some(inner));
        assert_eq!(bounds(runtime, "resize anchor").unwrap().size, square(50.));
        let tree = runtime.tree();
        for key in [
            "inner overlay",
            "outer overlay",
            "resize anchor",
            "resize popup",
        ] {
            let id = tree.element_with_key(&key.into()).unwrap();
            assert_eq!(
                tree.render_needs_layout(tree.render_id(id).unwrap()),
                Some(false)
            );
        }
    };
    frame(&mut runtime);
    assert_geometry(&runtime, 100.);
    assert_eq!(*seen_base.borrow(), [square(100.)]);
    assert_eq!(*seen_popup.borrow(), [square(100.)]);
    let popup = runtime
        .tree()
        .element_with_key(&"resize popup".into())
        .unwrap();
    dimensions.set(150.);
    revision.set(1);
    frame(&mut runtime);
    assert_geometry(&runtime, 150.);
    assert_eq!(*seen_base.borrow(), [square(100.), square(150.)]);
    assert_eq!(*seen_popup.borrow(), [square(100.), square(150.)]);
    assert_eq!(
        runtime.tree().element_with_key(&"resize popup".into()),
        Some(popup)
    );
    frame(&mut runtime);
    assert_eq!(seen_base.borrow().len(), 2);
    assert_eq!(seen_popup.borrow().len(), 2);
}

/// overlay_portal_test.dart:1955, with disjoint differently sized hosts
/// that both remain mounted after the keyed portal's reparent.
#[test]
fn reparenting_a_live_portal_rebinds_to_the_second_measured_host() {
    use incular_core::{Color, InputEvent, PointerPhase};
    use incular_rendering::PaintCommand;
    use incular_widgets::{GlobalKey, HitTestBehavior, Listener, Positioned, Stack};

    const INK: Color = Color::rgba(181, 52, 101, 255);
    let portal_key = GlobalKey::new();
    let controller = OverlayPortalController::new();
    controller.show();
    let move_to_second = Rc::new(Cell::new(false));
    let presentation_revision = Rc::new(Cell::new(0));
    let sizes = [Rc::new(Cell::new(100.)), Rc::new(Cell::new(160.))];
    let host_revisions = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
    let seen = Rc::new(RefCell::new(Vec::new()));
    let downs = Rc::new(Cell::new(0));
    let portal = Widget::from(
        OverlayPortal::new(Widget::from(SizedBox::square(20.)).with_key("transferred anchor"))
            .controller(controller.clone())
            .presentation(TransientPresentation::Overlay)
            .overlay_child_layout_builder({
                let (seen, downs) = (seen.clone(), downs.clone());
                move |_, info| {
                    if info.overlay_size != Size::ZERO {
                        seen.borrow_mut().push(info.overlay_size);
                    }
                    let downs = downs.clone();
                    let listener = Listener::new(Widget::box_(Size::new(24., 20.), INK))
                        .behavior(HitTestBehavior::Opaque)
                        .on_pointer_down(move |_| downs.set(downs.get() + 1));
                    Stack::new([Widget::from(
                        Positioned::new(Widget::from(listener).with_key("transferred popup"))
                            .right(10.)
                            .bottom(10.),
                    )])
                    .into()
                }
            }),
    )
    .with_key(portal_key);
    let root = Widget::stateful_builder(presentation_revision.clone(), {
        let (move_to_second, sizes, host_revisions) = (
            move_to_second.clone(),
            sizes.clone(),
            host_revisions.clone(),
        );
        move |_| {
            let slots = std::array::from_fn::<_, 2, _>(|index| {
                let size = sizes[index].clone();
                let child = if usize::from(move_to_second.get()) == index {
                    portal.clone()
                } else {
                    SizedBox::shrink().into()
                };
                let overlay = Overlay::wrap(Center::new(child)).with_key(if index == 0 {
                    "manual A"
                } else {
                    "manual B"
                });
                Widget::stateful_builder(host_revisions[index].clone(), move |_| {
                    let (x, y) = if index == 0 { (10., 20.) } else { (260., 30.) };
                    Positioned::new(SizedBox::square(size.get()).child(overlay.clone()))
                        .left(x)
                        .top(y)
                        .into()
                })
            });
            Stack::new(slots).into()
        }
    });
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, root).into()).unwrap();
    let render = |runtime: &mut Runtime| {
        let (list, _) = runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        assert_eq!(
            list.expanded()
                .commands()
                .iter()
                .filter(|cmd| { matches!(cmd, PaintCommand::Rect { color, .. } if *color == INK) })
                .count(),
            1
        );
        assert!(!runtime.frame_requested());
    };
    let tap = |runtime: &mut Runtime, at| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer {
                phase,
                position: at,
            });
        }
    };
    let at_a = Offset::new(88., 100.);
    let at_b = Offset::new(398., 170.);
    let at_b_resized = Offset::new(428., 200.);
    render(&mut runtime);
    let ids = |runtime: &Runtime| {
        ["manual A", "manual B", "transferred anchor"].map(|key| {
            runtime
                .tree()
                .element_with_key(&key.into())
                .expect("retained element")
        })
    };
    let initial = ids(&runtime);
    assert_eq!(*seen.borrow(), [square(100.)]);
    tap(&mut runtime, at_a);
    assert_eq!(downs.get(), 1);

    move_to_second.set(true);
    presentation_revision.set(1);
    render(&mut runtime);
    assert_eq!(ids(&runtime), initial);
    assert!(controller.is_showing());
    assert_eq!(*seen.borrow(), [square(100.), square(160.)]);
    tap(&mut runtime, at_a);
    assert_eq!(downs.get(), 1);
    tap(&mut runtime, at_b);
    assert_eq!(downs.get(), 2);

    sizes[0].set(130.);
    host_revisions[0].set(1);
    render(&mut runtime);
    assert_eq!(*seen.borrow(), [square(100.), square(160.)]);
    sizes[1].set(190.);
    host_revisions[1].set(1);
    render(&mut runtime);
    assert_eq!(*seen.borrow(), [square(100.), square(160.), square(190.)]);
    assert_eq!(ids(&runtime), initial);
    tap(&mut runtime, at_b);
    assert_eq!(downs.get(), 2);
    tap(&mut runtime, at_b_resized);
    assert_eq!(downs.get(), 3);
}

#[test]
fn moving_a_manual_overlay_moves_its_popup_without_rebuilding_local_layout() {
    use incular_core::{
        Color, InputEvent, Matrix4, PointerDeviceKind, PointerPhase, Transform as Affine,
    };
    use incular_platform::{HoverDeviceChange, HoverDeviceEvent, PlatformEvent};
    use incular_rendering::PaintCommand;
    use incular_widgets::{
        Align, Alignment, GestureDetector, HitTestBehavior, MouseRegion, Positioned, Stack,
        Transform,
    };

    const INK: Color = Color::rgba(24, 91, 38, 255);
    let calls = Rc::new(Cell::new(0));
    let taps = Rc::new(Cell::new(0));
    let hover = Rc::new(RefCell::new(Vec::new()));
    let info = Rc::new(Cell::new(None));
    let portal = OverlayPortal::new(SizedBox::square(10.))
        .presentation(TransientPresentation::Overlay)
        .show(true)
        .overlay_child_layout_builder({
            let (calls, taps, observed, hover) =
                (calls.clone(), taps.clone(), info.clone(), hover.clone());
            move |_, layout| {
                calls.set(calls.get() + 1);
                observed.set(Some(layout));
                let listener = GestureDetector::new(Widget::box_(Size::new(12., 10.), INK))
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap_down({
                        let taps = taps.clone();
                        move |_| taps.set(taps.get() + 1)
                    });
                Stack::new([Widget::from(
                    Positioned::new(
                        MouseRegion::new(Widget::from(listener).with_key("moving popup"))
                            .on_enter({
                                let hover = hover.clone();
                                move |event| {
                                    hover
                                        .borrow_mut()
                                        .push((PointerPhase::Enter, event.local_position))
                                }
                            })
                            .on_exit({
                                let hover = hover.clone();
                                move |event| {
                                    hover
                                        .borrow_mut()
                                        .push((PointerPhase::Exit, event.local_position))
                                }
                            }),
                    )
                    .left(30.)
                    .top(40.),
                )])
                .into()
            }
        });
    let host = Overlay::wrap(Center::new(portal));
    let stamp = Rc::new(Cell::new(0));
    let host_transform = Rc::new(Cell::new(Affine::translation(Offset::new(10., 20.))));
    let child = Widget::stateful_builder(stamp.clone(), {
        let host_transform = host_transform.clone();
        let host = Widget::from(SizedBox::square(100.).child(host));
        move |_| Transform::new(host_transform.get(), host.clone()).into()
    });
    let mut runtime = Runtime::new(Align::new(Alignment::TOP_LEFT, child).into()).unwrap();
    frame(&mut runtime);
    let initial = info.get().unwrap();
    assert_eq!(
        initial.child_paint_transform,
        Matrix4::translation(45., 45., 0.)
    );
    assert_eq!(
        bounds(&runtime, "moving popup").unwrap().origin,
        Offset::new(40., 60.)
    );
    let initial_count = calls.get();
    let popup = runtime
        .tree()
        .element_with_key(&"moving popup".into())
        .unwrap();

    let translated = Affine::translation(Offset::new(70., 90.));
    host_transform.set(translated);
    stamp.set(1);
    let (paint, _) = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(
        bounds(&runtime, "moving popup").unwrap().origin,
        Offset::new(100., 130.)
    );
    assert_eq!(
        runtime.tree().element_with_key(&"moving popup".into()),
        Some(popup)
    );
    assert_eq!(calls.get(), initial_count);
    assert_eq!(info.get(), Some(initial));
    let mut transforms = vec![Affine::IDENTITY];
    let mut drawn = Vec::new();
    for command in paint.expanded().commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                transforms.push(transforms.last().unwrap().then(*transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::Rect { rect, color } if *color == INK => {
                drawn.push(transforms.last().unwrap().transform_rect_bbox(*rect));
            }
            _ => {}
        }
    }
    assert_eq!(
        drawn,
        [Rect::from_origin_size(
            Offset::new(100., 130.),
            Size::new(12., 10.)
        )]
    );

    for (at, expected) in [(Offset::new(42., 62.), 0), (Offset::new(102., 132.), 1)] {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Touch,
                phase,
                position: at,
                buttons: u32::from(phase == PointerPhase::Down),
                button: Some(incular_core::PRIMARY_POINTER_BUTTON),
                sample: Default::default(),
            });
        }
        assert_eq!(
            taps.get(),
            expected,
            "at {at:?}, hit {:?}",
            runtime.tree().hit_test(at)
        );
    }

    // A zero-scale host has no inverse in view space. The layout
    // callback still observes the same direct child-to-overlay matrix.
    host_transform.set(Affine::from_coefficients([0., 0., 0., 0., 70., 90.]));
    stamp.set(2);
    frame(&mut runtime);
    assert_eq!(calls.get(), initial_count);
    assert_eq!(info.get(), Some(initial));
    assert_eq!(
        runtime.tree().element_layout_size(popup),
        Some(Size::new(12., 10.))
    );
    assert!(runtime.tree().hit_test(Offset::new(102., 132.)).is_none());

    host_transform.set(translated);
    stamp.set(3);
    frame(&mut runtime);
    assert_eq!(calls.get(), initial_count);
    assert_eq!(
        runtime.tree().element_with_key(&"moving popup".into()),
        Some(popup)
    );
    assert_eq!(
        bounds(&runtime, "moving popup").unwrap().origin,
        Offset::new(100., 130.)
    );
    assert!(runtime.tree().hit_test(Offset::new(102., 132.)).is_some());

    hover.borrow_mut().clear();
    let position = Offset::new(102., 132.);
    let _ = runtime.handle_platform_event(PlatformEvent::HoverDevice(HoverDeviceEvent {
        pointer: 8,
        device: 8,
        kind: PointerDeviceKind::Mouse,
        position,
        change: HoverDeviceChange::Added,
    }));
    let local = Offset::new(2., 2.);
    assert_eq!(*hover.borrow(), [(PointerPhase::Enter, local)]);
    host_transform.set(Affine::translation(Offset::new(10., 20.)));
    stamp.set(4);
    frame(&mut runtime);
    assert_eq!(
        *hover.borrow(),
        [(PointerPhase::Enter, local), (PointerPhase::Exit, local)]
    );
    host_transform.set(translated);
    stamp.set(5);
    frame(&mut runtime);
    assert_eq!(
        *hover.borrow(),
        [
            (PointerPhase::Enter, local),
            (PointerPhase::Exit, local),
            (PointerPhase::Enter, local)
        ]
    );
    assert_eq!(calls.get(), initial_count);
}
