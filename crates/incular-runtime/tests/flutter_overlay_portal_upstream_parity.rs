//! Public retained OverlayPortal comparisons with Flutter 3.50.0.
//! Incular uses a declarative show flag and a view-local transient rather
//! than Flutter's imperative controller attached to an explicit OverlayEntry.

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Rect, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, Directionality, GestureDetector, OverlayPortal, SizedBox, TextDirection,
    TransientPlacement, TransientPresentation, TransientSide, Widget,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

struct Host {
    runtime: Runtime,
    now: Instant,
}

impl Host {
    fn mount(widget: Widget) -> Self {
        let mut host = Self {
            runtime: Runtime::new(widget).expect("mount portal scene"),
            now: Instant::now(),
        };
        host.frame();
        host
    }

    fn frame(&mut self) {
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), self.now)
            .expect("run portal frame");
        self.now += Duration::from_millis(16);
    }

    fn tap(&mut self, position: Offset) {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = self
                .runtime
                .handle_input_at(InputEvent::Pointer { phase, position }, self.now);
            self.now += Duration::from_millis(1);
        }
    }
}

fn portal(child: impl Into<Widget>) -> OverlayPortal {
    OverlayPortal::new(child).presentation(TransientPresentation::Overlay)
}

/// overlay_portal_test.dart:765. Observe the subtree only after each pump;
/// the revision advances the retained host without replacing the root.
#[test]
fn portal_mounts_and_unmounts_its_child_after_show_and_hide() {
    let show = Rc::new(Cell::new(false));
    let revision = Rc::new(Cell::new(0_u64));
    let root = Widget::stateful_builder(revision.clone(), {
        let show = show.clone();
        move |_| {
            portal(SizedBox::shrink())
                .overlay_child(
                    Widget::box_(Size::new(1., 1.), Color::WHITE).with_key("portal target"),
                )
                .show(show.get())
                .into()
        }
    });
    let mut host = Host::mount(root);
    let observe = |host: &Host| {
        (
            host.runtime
                .tree()
                .element_with_key(&"portal target".into())
                .is_some(),
            host.runtime.transient_surfaces().len(),
        )
    };
    assert_eq!(observe(&host), (false, 0));
    host.frame();
    assert_eq!(observe(&host), (false, 0));
    let mut observed = Vec::new();
    for visible in [true, false, true] {
        show.set(visible);
        revision.set(revision.get() + 1);
        host.frame();
        observed.push(observe(&host));
    }
    assert_eq!(observed, [(true, 1), (false, 0), (true, 1)]);
}

/// overlay_portal_test.dart:810. The overlay subtree builder is a public
/// Builder passed as a child, not an identically named callback on the portal.
#[test]
fn hidden_portal_does_not_evaluate_its_overlay_subtree_builder() {
    let show = Rc::new(Cell::new(false));
    let revision = Rc::new(Cell::new(0_u64));
    let built = Rc::new(Cell::new(0));
    let root = Widget::stateful_builder(revision.clone(), {
        let (show, built) = (show.clone(), built.clone());
        move |_| {
            let built = built.clone();
            portal(SizedBox::shrink())
                .overlay_child(Builder::new(move |_| {
                    built.set(built.get() + 1);
                    SizedBox::shrink().into()
                }))
                .show(show.get())
                .into()
        }
    });
    let mut host = Host::mount(root);
    assert_eq!(built.get(), 0);
    host.frame();
    assert_eq!(built.get(), 0);
    show.set(true);
    revision.set(1);
    host.frame();
    assert_eq!(
        built.get(),
        1,
        "positive control: visible builder is called"
    );
}

/// overlay_portal_test.dart:104. The overlay child builds in the portal's
/// declaration context, inside the local Directionality, not the outer one.
#[test]
fn portal_child_reads_updated_directionality_at_declaration_site() {
    let direction = Rc::new(Cell::new(TextDirection::Rtl));
    let revision = Rc::new(Cell::new(0_u64));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let inner = Widget::stateful_builder(revision.clone(), {
        let (direction, seen) = (direction.clone(), seen.clone());
        move |_| {
            let seen = seen.clone();
            Directionality::new(
                direction.get(),
                portal(SizedBox::shrink())
                    .overlay_child(Builder::new(move |context| {
                        seen.borrow_mut().push(context.text_direction());
                        SizedBox::shrink().into()
                    }))
                    .show(true),
            )
            .into()
        }
    });
    let mut host = Host::mount(Directionality::new(TextDirection::Ltr, inner).into());
    assert_eq!(*seen.borrow(), [Some(TextDirection::Rtl)]);
    direction.set(TextDirection::Ltr);
    revision.set(1);
    host.frame();
    assert_eq!(
        *seen.borrow(),
        [Some(TextDirection::Rtl), Some(TextDirection::Ltr)]
    );
}

/// overlay_portal_test.dart:893. Both targets are 1x1. Use a zero-margin
/// explicit anchor point to place it at Flutter's two absolute coordinates;
/// the test compares hit routing, not default anchored placement.
#[test]
fn portal_child_hit_moves_to_its_new_position_on_the_next_frame() {
    let offset = Rc::new(Cell::new(0.));
    let revision = Rc::new(Cell::new(0_u64));
    let taps = Rc::new(Cell::new(0));
    let root = Widget::stateful_builder(revision.clone(), {
        let (offset, taps) = (offset.clone(), taps.clone());
        move |_| {
            let taps = taps.clone();
            portal(SizedBox::shrink())
                .overlay_child(
                    GestureDetector::new(Widget::box_(Size::new(1., 1.), Color::WHITE))
                        .on_tap(move || taps.set(taps.get() + 1)),
                )
                .anchor_point(Offset::new(offset.get(), offset.get()))
                .placement(
                    TransientPlacement::new()
                        .side(TransientSide::Bottom)
                        .safe_margin(EdgeInsets::ZERO),
                )
                .show(true)
                .into()
        }
    });
    let mut host = Host::mount(root);
    let rect = |host: &Host| host.runtime.transient_surfaces()[0].content_rect;
    assert_eq!(
        rect(&host),
        Rect::from_origin_size(Offset::ZERO, Size::new(1., 1.))
    );
    host.tap(Offset::new(0.5, 0.5));
    assert_eq!(taps.get(), 1);
    offset.set(50.);
    revision.set(1);
    host.frame();
    assert_eq!(
        rect(&host),
        Rect::from_origin_size(Offset::new(50., 50.), Size::new(1., 1.))
    );
    host.tap(Offset::new(0.5, 0.5));
    assert_eq!(taps.get(), 1);
    host.tap(Offset::new(50.5, 50.5));
    assert_eq!(taps.get(), 2);
}

#[test]
fn a_root_portal_reads_the_outer_overlay_insets_without_losing_its_local_inheritance() {
    use incular_config::RuntimeEnvironment;
    use incular_widgets::{MediaQuery, OverlayHost, OverlayPortalController};

    let controller = OverlayPortalController::new();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let shown = portal(SizedBox::shrink())
        .controller(controller.clone())
        .root_overlay(true)
        .overlay_child_builder({
            let seen = seen.clone();
            move |context| {
                seen.borrow_mut().push((
                    context.media_query_padding(),
                    context.media_query_size(),
                    context.text_direction(),
                ));
                SizedBox::square(20.).into()
            }
        });
    let inner = RuntimeEnvironment {
        viewport: Size::new(400., 300.),
        safe_insets: EdgeInsets::all(20.),
        ..RuntimeEnvironment::default()
    };
    let outer = RuntimeEnvironment {
        viewport: Size::new(800., 600.),
        safe_insets: EdgeInsets::all(10.),
        ..RuntimeEnvironment::default()
    };
    let mut host = Host::mount(
        MediaQuery::new(
            outer,
            OverlayHost::new(MediaQuery::new(
                inner,
                OverlayHost::new(Directionality::new(TextDirection::Rtl, shown)),
            )),
        )
        .into(),
    );
    assert!(seen.borrow().is_empty());
    controller.show();
    host.frame();
    assert_eq!(
        seen.borrow().last(),
        Some(&(
            Some(EdgeInsets::all(10.)),
            Some(Size::new(400., 300.)),
            Some(TextDirection::Rtl),
        ))
    );
}

#[test]
fn the_nearest_overlay_supplies_all_three_insets_and_updates_an_open_portal() {
    use incular_config::RuntimeEnvironment;
    use incular_widgets::{MediaQuery, OverlayHost, OverlayPortalController};

    let seen = Rc::new(RefCell::new(Vec::new()));
    let controller = OverlayPortalController::new();
    let declared = RuntimeEnvironment {
        viewport: Size::new(800., 600.),
        ..RuntimeEnvironment::default()
    };
    let body = MediaQuery::new(
        declared.clone(),
        portal(SizedBox::shrink())
            .controller(controller.clone())
            .overlay_child_builder({
                let seen = seen.clone();
                move |context| {
                    seen.borrow_mut().push((
                        context.media_query_padding(),
                        context.media_query_view_insets(),
                        context.media_query_view_padding(),
                        context.media_query_size(),
                    ));
                    SizedBox::square(20.).into()
                }
            }),
    );
    let inset = Rc::new(Cell::new(300.));
    let revision = Rc::new(Cell::new(0));
    let safe = EdgeInsets::all(10.);
    let view_padding = EdgeInsets {
        top: 50.,
        bottom: 20.,
        ..EdgeInsets::default()
    };
    let root = Widget::stateful_builder(revision.clone(), {
        let inset = inset.clone();
        let body = Widget::from(body);
        move |_| {
            let mut outer = declared.clone();
            outer.safe_insets = safe;
            outer.view_insets = EdgeInsets {
                bottom: inset.get(),
                ..EdgeInsets::default()
            };
            outer.view_padding = view_padding;
            MediaQuery::new(outer, OverlayHost::new(body.clone())).into()
        }
    });
    let mut host = Host::mount(root);
    controller.show();
    host.frame();
    let check = |bottom| {
        assert_eq!(
            seen.borrow().last(),
            Some(&(
                Some(safe),
                Some(EdgeInsets {
                    bottom,
                    ..EdgeInsets::default()
                }),
                Some(view_padding),
                Some(Size::new(800., 600.)),
            ))
        );
    };
    check(300.);
    inset.set(120.);
    revision.set(1);
    host.frame();
    check(120.);
}

#[test]
fn toggling_one_portal_twice_keeps_the_siblings_semantics_attached() {
    use incular_widgets::internal::Key;
    use incular_widgets::{
        Column, ExcludeSemantics, GlobalKey, OverlayHost, OverlayPortalController, Semantics, Text,
    };
    use std::collections::HashSet;

    let controller = OverlayPortalController::new();
    let sibling_controller = OverlayPortalController::new();
    let popup_key = GlobalKey::new();
    let sibling = portal(Semantics::new(Text::new("sibling")).explicit_child_nodes(true))
        .controller(sibling_controller)
        .overlay_child_layout_builder(|_, _| SizedBox::shrink().into());
    let changing = portal(Semantics::new(Text::new("anchor")).explicit_child_nodes(true))
        .controller(controller.clone())
        .overlay_child_layout_builder(move |_, _| {
            Widget::from(Text::new("overlay child")).with_key(popup_key)
        });
    let nested = SizedBox::new()
        .width(200.)
        .height(100.)
        .child(OverlayHost::new(ExcludeSemantics::new(changing)));
    let root = Directionality::new(
        TextDirection::Ltr,
        OverlayHost::new(
            Semantics::new(Column::new([Widget::from(sibling), nested.into()])).container(true),
        ),
    );
    let mut host = Host::mount(root.into());
    host.runtime.set_platform_semantics_enabled(true);
    host.frame();

    let check = |host: &Host, popup: bool| {
        let tree = host.runtime.tree();
        assert_eq!(
            tree.element_with_key(&Key::Global(popup_key)).is_some(),
            popup
        );
        let semantics = tree.semantics();
        assert_eq!(
            semantics.roots().len(),
            1,
            "the explicit semantics container is the root"
        );
        let mut reached = HashSet::new();
        let mut work = vec![semantics.root().unwrap()];
        while let Some(id) = work.pop() {
            assert!(reached.insert(id), "a live node cannot be attached twice");
            work.extend(&semantics.node(id).expect("live semantic node").children);
        }
        assert_eq!(
            reached.len(),
            semantics.len(),
            "no unattached semantic node"
        );
        assert!(
            semantics
                .iter()
                .any(|(_, node)| node.label.as_deref() == Some("sibling"))
        );
    };
    check(&host, false);
    for _ in 0..2 {
        controller.show();
        host.frame();
        check(&host, true);
        controller.hide();
        host.frame();
        check(&host, false);
    }
}
