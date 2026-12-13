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

#[test]
fn a_kept_alive_offscreen_portal_loses_only_its_anchor_semantics_and_paint() {
    use incular_rendering::PaintCommand;
    use incular_text::TextStyle;
    use incular_widgets::OverlayPortalController;
    use incular_widgets::internal::Key;
    use incular_widgets::{
        GlobalKey, KeepAlive, ListView, OverlayHost, Positioned, ScrollController, Semantics,
        Stack, Text,
    };

    let anchor = GlobalKey::new();
    let popup = GlobalKey::new();
    let visibility = OverlayPortalController::new();
    let taps = Rc::new(Cell::new(0));
    visibility.show();
    let a = Color::rgba(190, 30, 40, 255);
    let b = Color::rgba(20, 40, 190, 255);
    let text = |label, color| Text::new(label).style(TextStyle::new().size(10.).color(color));
    let opening = portal(Widget::from(text("A", a)).with_key(anchor))
        .controller(visibility.clone())
        .overlay_child_layout_builder({
            let taps = taps.clone();
            move |_, _| {
                let text = GestureDetector::new(text("B", b)).on_tap({
                    let taps = taps.clone();
                    move || taps.set(taps.get() + 1)
                });
                Stack::new([Positioned::new(Widget::from(text).with_key(popup))
                    .left(0.)
                    .top(0.)])
                .into()
            }
        });
    let item = KeepAlive::new(
        true,
        Semantics::new(opening)
            .container(true)
            .explicit_child_nodes(true),
    );
    let controller = ScrollController::new().with_initial_scroll_offset(10.);
    let list = ListView::new([
        Widget::from(SizedBox::new().height(600.)),
        Widget::from(item),
    ])
    .controller(controller.clone())
    .cache_extent(0.)
    .add_automatic_keep_alives(false);
    let mut host =
        Host::mount(Directionality::new(TextDirection::Ltr, OverlayHost::new(list)).into());
    host.runtime.set_platform_semantics_enabled(true);
    host.frame();
    let ids = |host: &Host| {
        let tree = host.runtime.tree();
        [anchor, popup].map(|key| {
            tree.element_with_key(&Key::Global(key))
                .expect("mounted portal child")
        })
    };
    let semantics = |host: &Host, label| {
        host.runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(label))
    };
    let before = ids(&host);
    assert!(semantics(&host, "A"));
    assert!(semantics(&host, "B"));

    controller.jump_to(0.);
    host.frame();
    assert_eq!(
        ids(&host),
        before,
        "no remount or collection of the retained anchor or popup"
    );
    let list = host.runtime.tree_mut().paint();
    let glyph_colors: Vec<_> = list
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::GlyphRun { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    assert_eq!(
        glyph_colors,
        [b],
        "only the visible overlay should be painted"
    );
    assert!(!semantics(&host, "A"));
    assert!(semantics(&host, "B"));
    host.tap(Offset::new(2., 2.));
    assert_eq!(taps.get(), 1, "the detached popup still receives pointers");

    controller.jump_to(10.);
    host.frame();
    assert_eq!(ids(&host), before);
    assert!(semantics(&host, "A") && semantics(&host, "B"));
    let painted = host.runtime.tree_mut().paint();
    assert_eq!(
        painted
            .expanded()
            .commands()
            .iter()
            .filter(|command| {
                matches!(command, PaintCommand::GlyphRun { color, .. } if *color == b)
            })
            .count(),
        1,
        "reattachment paints the popup only once"
    );
    visibility.hide();
    host.frame();
    assert!(semantics(&host, "A") && !semantics(&host, "B"));
    assert!(host.runtime.transient_surfaces().is_empty());
}

#[test]
fn a_cache_only_anchor_and_its_popup_keep_their_own_semantic_extents() {
    use incular_widgets::{ListView, OverlayHost, Positioned, Semantics, Stack};

    let a = Semantics::new(SizedBox::new().height(10.)).label("A");
    let popup = portal(a)
        .overlay_child_layout_builder(|_, _| {
            let label = Semantics::new(SizedBox::square(10.)).label("B");
            Stack::new([Positioned::new(label).left(0.).top(0.)]).into()
        })
        .show(true);
    let list = ListView::new([
        Widget::from(SizedBox::new().height(600.)),
        Widget::from(
            Semantics::new(popup)
                .container(true)
                .explicit_child_nodes(true),
        ),
    ])
    .cache_extent(50.);
    let mut host =
        Host::mount(Directionality::new(TextDirection::Ltr, OverlayHost::new(list)).into());
    host.runtime.set_platform_semantics_enabled(true);
    host.frame();

    let semantics = host.runtime.tree().semantics();
    let node = |label| {
        let mut nodes = semantics
            .iter()
            .filter(|(_, node)| node.label.as_deref() == Some(label));
        let node = nodes
            .next()
            .expect("semantic node for cached anchor or popup")
            .1;
        assert!(nodes.next().is_none());
        node
    };
    let a = node("A");
    let b = node("B");
    assert_eq!(a.bounds.size, Size::new(800., 10.));
    assert_eq!(
        b.bounds,
        Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.))
    );
    assert!(!b.state.hidden);
}

#[test]
fn a_portal_built_during_layout_opens_on_its_first_frame() {
    use incular_widgets::{LayoutBuilder, OverlayHost, OverlayPortalController};

    let controller = OverlayPortalController::new();
    controller.show();
    let layout = LayoutBuilder::new(move |_, constraints| {
        assert_eq!(constraints.max_width(), 800.);
        portal(SizedBox::square(10.))
            .controller(controller.clone())
            .overlay_child(Widget::box_(Size::new(15., 15.), Color::WHITE).with_key("layout popup"))
            .into()
    });
    let host = Host::mount(OverlayHost::new(layout).into());
    assert_eq!(host.runtime.transient_surfaces().len(), 1);
    let tree = host.runtime.tree();
    let popup = tree.element_with_key(&"layout popup".into()).unwrap();
    assert_eq!(
        tree.element_bounds(popup).unwrap().size,
        Size::new(15., 15.)
    );
}

fn insert_nested_portal_from_layout(with_positioned_parent: bool) {
    use incular_widgets::{LayoutBuilder, OverlayHost, OverlayPortalController, Positioned, Stack};

    let outer = OverlayPortalController::new();
    let inner = OverlayPortalController::new();
    if !with_positioned_parent {
        outer.show();
        inner.show();
    }
    let show_child = Rc::new(Cell::new(false));
    let revision = Rc::new(Cell::new(0));
    let root = Widget::stateful_builder(revision.clone(), {
        let (outer, inner, show_child) = (outer.clone(), inner.clone(), show_child.clone());
        move |_| {
            let child: Widget = if show_child.get() {
                LayoutBuilder::new({
                    let inner = inner.clone();
                    move |_, _| {
                        portal(SizedBox::square(10.))
                            .controller(inner.clone())
                            .overlay_child(
                                Widget::box_(Size::new(12., 12.), Color::WHITE)
                                    .with_key("inner popup"),
                            )
                            .into()
                    }
                })
                .into()
            } else {
                SizedBox::shrink().into()
            };
            let parent = portal(child).controller(outer.clone()).overlay_child(
                Widget::box_(Size::new(15., 15.), Color::WHITE).with_key("outer popup"),
            );
            let body: Widget = if with_positioned_parent {
                Stack::new([Positioned::new(parent).left(0.).top(0.)]).into()
            } else {
                parent.into()
            };
            OverlayHost::new(body).into()
        }
    });
    let mut host = Host::mount(root);
    assert_eq!(
        host.runtime.transient_surfaces().len(),
        usize::from(!with_positioned_parent)
    );
    if with_positioned_parent {
        outer.show();
        inner.show();
    }
    show_child.set(true);
    revision.set(1);
    host.frame();
    assert_eq!(host.runtime.transient_surfaces().len(), 2);
    for (key, size) in [("outer popup", 15.), ("inner popup", 12.)] {
        let tree = host.runtime.tree();
        let node = tree.element_with_key(&key.into()).unwrap();
        assert_eq!(
            tree.element_bounds(node).unwrap().size,
            Size::new(size, size)
        );
    }
}

#[test]
fn inserting_a_layout_builder_inside_an_open_portal_mounts_the_nested_popup() {
    insert_nested_portal_from_layout(false);
}

#[test]
fn positioned_portals_can_open_in_the_same_frame_as_layout_inserts_a_child() {
    insert_nested_portal_from_layout(true);
}

#[test]
fn resizing_a_layout_builder_adds_and_removes_its_portal_during_layout() {
    use incular_widgets::{Center, LayoutBuilder, OverlayHost, OverlayPortalController};

    let controller = OverlayPortalController::new();
    let size = Rc::new(Cell::new(0.));
    let revision = Rc::new(Cell::new(0));
    let root = Widget::stateful_builder(revision.clone(), {
        let (controller, size) = (controller.clone(), size.clone());
        move |_| {
            let controller = controller.clone();
            OverlayHost::new(Center::new(SizedBox::square(size.get()).child(
                LayoutBuilder::new(move |_, constraints| {
                    if constraints.max_height() > 0. {
                        portal(SizedBox::square(10.))
                            .controller(controller.clone())
                            .overlay_child(
                                Widget::box_(Size::new(20., 20.), Color::WHITE)
                                    .with_key("resize popup"),
                            )
                            .into()
                    } else {
                        SizedBox::shrink().into()
                    }
                }),
            )))
            .into()
        }
    });
    let mut host = Host::mount(root);
    controller.show();
    host.frame();
    let present = |host: &Host| {
        host.runtime
            .tree()
            .element_with_key(&"resize popup".into())
            .is_some()
    };
    assert!(!present(&host));
    size.set(300.);
    revision.set(1);
    host.frame();
    assert!(present(&host));
    assert_eq!(host.runtime.transient_surfaces().len(), 1);
    size.set(0.);
    revision.set(2);
    host.frame();
    assert!(!present(&host));
    assert!(host.runtime.transient_surfaces().is_empty());
}

#[test]
fn a_deep_dirty_anchor_is_already_laid_out_when_the_popup_layout_runs() {
    use incular_widgets::{
        Align, Alignment, GlobalKey, LayoutBuilder, OverlayHost, OverlayPortalController,
    };

    let controller = OverlayPortalController::new();
    controller.show();
    let anchor = GlobalKey::new();
    let length = Rc::new(Cell::new(12.));
    let revision = Rc::new(Cell::new(0));
    let observed = Rc::new(RefCell::new(Vec::new()));
    let measurement = Rc::new(Cell::new(None));
    let root = Widget::stateful_builder(revision.clone(), {
        let (length, observed, measurement) =
            (length.clone(), observed.clone(), measurement.clone());
        move |_| {
            let extent = length.get();
            let check = observed.clone();
            let measured = measurement.clone();
            let anchor_layout = LayoutBuilder::new(move |_, constraints| {
                measured.set(Some(Size::new(
                    constraints.max_width(),
                    constraints.max_height(),
                )));
                SizedBox::shrink().into()
            });
            let seen = measurement.clone();
            let anchor_child =
                Widget::from(SizedBox::square(extent).child(anchor_layout)).with_key(anchor);
            let content = portal(anchor_child)
                .controller(controller.clone())
                .overlay_child(LayoutBuilder::new(move |_, _| {
                    assert_eq!(seen.get(), Some(Size::new(extent, extent)));
                    check.borrow_mut().push(extent);
                    SizedBox::square(20.).into()
                }));
            let mut deep: Widget = Align::new(Alignment::TOP_LEFT, content).into();
            for _ in 0..50 {
                deep = SizedBox::square(50.).child(deep).into();
            }
            OverlayHost::new(deep).into()
        }
    });
    let mut host = Host::mount(root);
    let first_layouts = observed.borrow().len();
    assert!(first_layouts > 0);
    assert!(observed.borrow().iter().all(|extent| *extent == 12.));
    length.set(30.);
    revision.set(1);
    host.frame();
    let seen = observed.borrow();
    assert!(!seen[first_layouts..].is_empty());
    assert!(seen[first_layouts..].iter().all(|extent| *extent == 30.));
    assert!(!host.runtime.frame_requested());
}

#[test]
fn root_portals_only_use_overlay_hosts_in_the_same_view_or_lookup_boundary() {
    use incular_config::RuntimeEnvironment;
    use incular_widgets::{
        LookupBoundary, MediaQuery, OverlayHost, OverlayPortalController, View, ViewId,
    };

    #[derive(Clone, Copy)]
    enum Boundary {
        None,
        Lookup,
        View,
    }
    fn env(safe: f32, bottom: f32, padding: f32, width: f32) -> RuntimeEnvironment {
        RuntimeEnvironment {
            viewport: Size::new(width, 200.),
            safe_insets: EdgeInsets::all(safe),
            view_insets: EdgeInsets {
                bottom,
                ..EdgeInsets::default()
            },
            view_padding: EdgeInsets::all(padding),
            ..RuntimeEnvironment::default()
        }
    }

    for (boundary, expected) in [
        (Boundary::None, (10., 30., 50.)),
        (Boundary::Lookup, (20., 45., 70.)),
        (Boundary::View, (20., 45., 70.)),
    ] {
        let controller = OverlayPortalController::new();
        let observed = Rc::new(RefCell::new(None));
        let overlay = portal(SizedBox::shrink())
            .controller(controller.clone())
            .root_overlay(true)
            .overlay_child_builder({
                let observed = observed.clone();
                move |ctx| {
                    *observed.borrow_mut() = Some((
                        ctx.media_query_padding(),
                        ctx.media_query_view_insets(),
                        ctx.media_query_view_padding(),
                        ctx.media_query_size(),
                        ctx.text_direction(),
                    ));
                    SizedBox::square(40.).into()
                }
            });
        let body: Widget = MediaQuery::new(
            env(3., 7., 8., 100.),
            Directionality::new(TextDirection::Rtl, overlay),
        )
        .into();
        let inside: Widget =
            MediaQuery::new(env(20., 45., 70., 400.), OverlayHost::new(body)).into();
        let boundary_child: Widget = match boundary {
            Boundary::None => inside,
            Boundary::Lookup => LookupBoundary::new(inside).into(),
            Boundary::View => View::new(ViewId::new(42), inside).into(),
        };
        let root = MediaQuery::new(env(10., 30., 50., 800.), OverlayHost::new(boundary_child));
        let mut host = Host::mount(root.into());
        assert!(observed.borrow().is_none());
        controller.show();
        host.frame();
        let (p, i, v) = expected;
        assert_eq!(
            *observed.borrow(),
            Some((
                Some(EdgeInsets::all(p)),
                Some(EdgeInsets {
                    bottom: i,
                    ..EdgeInsets::default()
                }),
                Some(EdgeInsets::all(v)),
                Some(Size::new(100., 200.)),
                Some(TextDirection::Rtl),
            )),
            "selected host padding={p}",
        );
    }
}

#[test]
fn a_side_views_root_portal_is_owned_and_painted_only_by_its_auxiliary_host() {
    use incular_config::RuntimeEnvironment;
    use incular_widgets::{
        AuxiliaryViewError, AuxiliaryViewHandle, AuxiliaryViewHost, AuxiliaryViewRequest,
        MediaQuery, OverlayHost, OverlayPortalController, View, ViewAnchor, ViewController, ViewId,
        ViewMetrics, internal::Key,
    };

    #[derive(Default)]
    struct PendingHost(RefCell<Option<AuxiliaryViewRequest>>);

    impl AuxiliaryViewHost for PendingHost {
        fn create(
            &self,
            request: AuxiliaryViewRequest,
        ) -> Result<AuxiliaryViewHandle, AuxiliaryViewError> {
            let view_id = request.view_id;
            assert!(self.0.replace(Some(request)).is_none());
            Ok(AuxiliaryViewHandle { view_id, token: 1 })
        }

        fn update(
            &self,
            handle: AuxiliaryViewHandle,
            request: AuxiliaryViewRequest,
        ) -> Result<(), AuxiliaryViewError> {
            assert_eq!(handle.view_id, request.view_id);
            self.0.replace(Some(request));
            Ok(())
        }

        fn dispose(&self, handle: AuxiliaryViewHandle) {
            assert!(
                self.0
                    .borrow()
                    .as_ref()
                    .is_some_and(|request| request.view_id == handle.view_id)
            );
            self.0.borrow_mut().take();
        }
    }

    let overlay = OverlayPortalController::new();
    let auxiliary = Rc::new(PendingHost::default());
    let padding = Rc::new(Cell::new(None));
    let side_id = ViewId::new(19);
    let side_metrics = ViewMetrics::new(280, 240, 1.);
    let side_environment = RuntimeEnvironment {
        safe_insets: EdgeInsets::all(17.),
        ..RuntimeEnvironment::default()
    };
    let side_root = OverlayHost::new(
        portal(SizedBox::square(100.))
            .controller(overlay.clone())
            .root_overlay(true)
            .overlay_child_builder({
                let padding = padding.clone();
                move |context| {
                    padding.set(context.media_query_padding());
                    Widget::box_(Size::new(24., 20.), Color::WHITE).with_key("side popup")
                }
            }),
    );
    let window = View::with_controller(
        ViewController::new(side_id, side_metrics, side_environment),
        side_root,
    );
    let main_root = MediaQuery::new(
        RuntimeEnvironment {
            safe_insets: EdgeInsets::all(65.),
            ..RuntimeEnvironment::default()
        },
        OverlayHost::new(
            ViewAnchor::with_view(window, SizedBox::square(20.)).host(auxiliary.clone()),
        ),
    );
    let mut primary = Host::mount(main_root.into());
    let request = auxiliary.0.borrow().as_ref().unwrap().clone();
    assert_eq!(request.view_id, side_id);
    let mut side = Runtime::new(request.child).unwrap();
    side.set_environment(request.environment);
    let bounds = Constraints::tight(request.metrics.logical_size());
    side.run_frame(bounds).unwrap();
    assert!(side.transient_surfaces().is_empty());
    assert!(primary.runtime.transient_surfaces().is_empty());

    overlay.show();
    primary.frame();
    let (paint, _) = side.run_frame(bounds).unwrap();
    let key = Key::from("side popup");
    assert!(primary.runtime.transient_surfaces().is_empty());
    assert!(primary.runtime.tree().element_with_key(&key).is_none());
    assert_eq!(side.transient_surfaces().len(), 1);
    assert!(side.tree().element_with_key(&key).is_some());
    assert_eq!(padding.get(), Some(EdgeInsets::all(17.)));
    assert!(paint.expanded().commands().iter().any(|command| matches!(
        command, incular_rendering::PaintCommand::Rect { color, .. } if *color == Color::WHITE
    )));
}

#[test]
fn partially_visible_anchor_and_popup_use_their_own_viewport_semantic_clips() {
    use incular_widgets::{ListView, OverlayHost, Positioned, Semantics, Stack};

    // Fixed 10-pixel rows reproduce the pinned test's text geometry
    // independently of system font discovery.
    let label = |name: &'static str| Semantics::new(SizedBox::new().height(10.)).label(name);
    let portal = portal(label("A"))
        .overlay_child_layout_builder(move |_, _| {
            let inner = ListView::new([
                Widget::from(SizedBox::new().height(3.)),
                Widget::from(label("B")),
            ]);
            Stack::new([Positioned::new(inner)
                .left(0.)
                .right(0.)
                .top(0.)
                .height(10.)])
            .into()
        })
        .show(true);
    let outer = ListView::new([
        Widget::from(SizedBox::new().height(595.)),
        Widget::from(
            Semantics::new(portal)
                .container(true)
                .explicit_child_nodes(true),
        ),
    ]);
    let mut host =
        Host::mount(Directionality::new(TextDirection::Ltr, OverlayHost::new(outer)).into());
    host.runtime.set_platform_semantics_enabled(true);
    host.frame();
    let tree = host.runtime.tree().semantics();
    let bounds = ["A", "B"].map(|name| {
        let mut matching = tree
            .iter()
            .filter(|(_, node)| node.label.as_deref() == Some(name));
        let (_, node) = matching.next().expect("visible semantics label");
        assert!(matching.next().is_none(), "label {name} must appear once");
        assert!(!node.state.hidden);
        node.bounds
    });
    assert_eq!(
        bounds,
        [
            Rect::from_origin_size(Offset::new(0., 595.), Size::new(800., 5.)),
            Rect::from_origin_size(Offset::new(0., 3.), Size::new(800., 7.)),
        ],
    );
}

/// overlay_portal_test.dart:3401. Padding resolves its placement only after
/// its child is laid out; the overlay must see that placement and source Z.
#[test]
fn overlay_layout_builder_observes_the_full_anchor_paint_matrix() {
    use incular_core::Matrix4;
    use incular_widgets::{Padding, Transform};

    let revision = Rc::new(Cell::new(0));
    let padding = Rc::new(Cell::new(EdgeInsets::only(10., 0., 0., 0.)));
    let depth = Rc::new(Cell::new(123.));
    let observed = Rc::new(RefCell::new(Vec::new()));
    let root = Widget::stateful_builder(revision.clone(), {
        let (padding, depth, observed) = (padding.clone(), depth.clone(), observed.clone());
        move |_| {
            let observed = observed.clone();
            let portal =
                portal(Widget::box_(Size::new(30., 40.), Color::WHITE).with_key("matrix anchor"))
                    .overlay_child_layout_builder(move |_, info| {
                        observed
                            .borrow_mut()
                            .push((info, info.child_paint_transform));
                        SizedBox::shrink().into()
                    })
                    .show(true);
            Transform::from_matrix4(
                Matrix4::translation(0., 0., depth.get()),
                Padding::new(padding.get(), portal),
            )
            .expect("the depth translation projects to a valid XY transform")
            .into()
        }
    });
    let mut host = Host::mount(root);
    let assert_latest = |x: f32, y: f32, z| {
        let (info, matrix) = *observed.borrow().last().expect("placed anchor");
        assert_eq!(matrix, Matrix4::translation(f64::from(x), f64::from(y), z));
        assert_eq!(info.anchor_rect.origin, Offset::new(x, y));
        assert_eq!(info.overlay_size, Size::new(800., 600.));
    };
    assert_latest(10., 0., 123.);
    let anchor = host
        .runtime
        .tree()
        .element_with_key(&"matrix anchor".into())
        .unwrap();
    padding.set(EdgeInsets::only(0., 20., 0., 0.));
    depth.set(321.);
    revision.set(1);
    host.frame();
    assert_latest(0., 20., 321.);
    assert_eq!(
        host.runtime
            .tree()
            .element_with_key(&"matrix anchor".into()),
        Some(anchor)
    );

    // Z-only invalidation isn't a layout shift or an affine paint change.
    depth.set(-45.);
    revision.set(2);
    host.frame();
    assert_latest(0., 20., -45.);
    let builds = observed.borrow().len();
    host.frame();
    assert_eq!(observed.borrow().len(), builds);
}

/// overlay_portal_test.dart:1124. Dirty both branches independently
/// behind 50 fixed-size ancestors, without rebuilding the root.
#[test]
fn view_overlay_lays_out_once_after_a_dirty_deep_anchor() {
    use incular_widgets::{Align, Alignment, OverlayHost, OverlayPortalController};

    let controller = OverlayPortalController::new();
    controller.show();
    let anchor_revision = Rc::new(Cell::new(0));
    let overlay_revision = Rc::new(Cell::new(0));
    let extent = Rc::new(Cell::new(12.));
    let measured = Rc::new(Cell::new(None));
    let layouts = Rc::new(RefCell::new(Vec::new()));
    let anchor = Widget::stateful_layout_builder(anchor_revision.clone(), {
        let (extent, measured) = (extent.clone(), measured.clone());
        move |_, _| {
            let length = extent.get();
            measured.set(Some(length));
            SizedBox::square(length).into()
        }
    });
    let overlay = portal(anchor.with_key("dirty anchor"))
        .controller(controller)
        .overlay_child_layout_builder({
            let (measured, layouts, revision) =
                (measured.clone(), layouts.clone(), overlay_revision.clone());
            move |_, info| {
                let (measured, layouts) = (measured.clone(), layouts.clone());
                Widget::stateful_layout_builder(revision.clone(), move |_, constraints| {
                    let size = Size::new(constraints.max_width(), constraints.max_height());
                    layouts
                        .borrow_mut()
                        .push((measured.get(), info.anchor_rect.size, size));
                    SizedBox::shrink().into()
                })
            }
        });
    let mut deep: Widget = Align::new(Alignment::TOP_LEFT, overlay).into();
    for _ in 0..50 {
        deep = SizedBox::square(50.).child(deep).into();
    }
    let mut host = Host::mount(OverlayHost::new(deep).into());
    let check_root = |host: &Host| {
        let tree = host.runtime.tree();
        assert_eq!(
            tree.render_needs_layout(tree.render_id(tree.root().unwrap()).unwrap()),
            Some(false),
        );
    };
    check_root(&host);
    let viewport = Size::new(800., 600.);
    let initial = (Some(12.), Size::new(12., 12.), viewport);
    assert_eq!(*layouts.borrow(), [initial]);

    extent.set(30.);
    anchor_revision.set(1);
    overlay_revision.set(1);
    host.frame();
    let updated = (Some(30.), Size::new(30., 30.), viewport);
    assert_eq!(*layouts.borrow(), [initial, updated]);
    check_root(&host);
    assert!(!host.runtime.frame_requested());
    host.frame();
    assert_eq!(*layouts.borrow(), [initial, updated]);
}

/// overlay_portal_test.dart:1245. Toggling the overlay is not a second
/// layout for a clean, independently retained sibling in the view.
#[test]
fn showing_and_hiding_a_view_overlay_does_not_relayout_a_clean_sibling() {
    use incular_widgets::{
        Align, Alignment, LayoutBuilder, OverlayHost, OverlayPortalController, Stack,
    };

    let controller = OverlayPortalController::new();
    let sibling_layouts = Rc::new(Cell::new(0));
    let sibling = LayoutBuilder::new({
        let layouts = sibling_layouts.clone();
        move |_, _| {
            layouts.set(layouts.get() + 1);
            SizedBox::shrink().into()
        }
    });
    let overlay_layouts = Rc::new(Cell::new(0));
    let content = portal(SizedBox::square(12.))
        .controller(controller.clone())
        .overlay_child_layout_builder({
            let (layouts, sibling) = (overlay_layouts.clone(), sibling_layouts.clone());
            move |_, info| {
                let (layouts, sibling) = (layouts.clone(), sibling.clone());
                Widget::from(LayoutBuilder::new(move |_, constraints| {
                    assert_eq!(info.overlay_size, Size::new(800., 600.));
                    assert_eq!(constraints, Constraints::tight(info.overlay_size));
                    assert_eq!(sibling.get(), 1);
                    layouts.set(layouts.get() + 1);
                    SizedBox::shrink().into()
                }))
                .with_key("view overlay")
            }
        });
    let mut deep: Widget = Align::new(Alignment::TOP_LEFT, content).into();
    for _ in 0..50 {
        deep = SizedBox::square(50.).child(deep).into();
    }
    let mut host = Host::mount(OverlayHost::new(Stack::new([Widget::from(sibling), deep])).into());
    let assert_state = |host: &Host, visible, expected_layouts| {
        let tree = host.runtime.tree();
        assert_eq!(
            tree.render_needs_layout(tree.render_id(tree.root().unwrap()).unwrap()),
            Some(false),
        );
        assert_eq!(sibling_layouts.get(), 1);
        assert_eq!(overlay_layouts.get(), expected_layouts);
        assert_eq!(
            host.runtime
                .tree()
                .element_with_key(&"view overlay".into())
                .is_some(),
            visible,
        );
        assert!(!host.runtime.frame_requested());
    };
    assert_state(&host, false, 0);
    controller.show();
    host.frame();
    assert_state(&host, true, 1);
    controller.hide();
    host.frame();
    assert_state(&host, false, 1);
}

#[test]
fn a_portal_discovered_by_deferred_layout_places_and_hits_in_the_same_frame() {
    use incular_widgets::{
        Align, Alignment, LayoutBuilder, OverlayPortalController, Positioned, Stack,
    };

    let nested = OverlayPortalController::new();
    nested.show();
    let taps = Rc::new(Cell::new(0));
    let root = Align::new(
        Alignment::TOP_LEFT,
        portal(SizedBox::square(10.))
            .show(true)
            .overlay_child_layout_builder({
                let (nested, taps) = (nested.clone(), taps.clone());
                move |_, _| {
                    let (nested, taps) = (nested.clone(), taps.clone());
                    LayoutBuilder::new(move |_, _| {
                        let taps = taps.clone();
                        portal(SizedBox::square(10.))
                            .controller(nested.clone())
                            .overlay_child_layout_builder(move |_, info| {
                                assert_eq!(info.overlay_size, Size::new(800., 600.));
                                let taps = taps.clone();
                                let button = Widget::from(
                                    GestureDetector::new(Widget::box_(
                                        Size::new(20., 20.),
                                        Color::WHITE,
                                    ))
                                    .behavior(incular_widgets::HitTestBehavior::Opaque)
                                    .on_tap(move || taps.set(taps.get() + 1)),
                                )
                                .with_key("deferred layout button");
                                Stack::new([Widget::from(
                                    Positioned::new(button).left(90.).top(70.),
                                )])
                                .into()
                            })
                            .into()
                    })
                    .into()
                }
            }),
    );
    let mut host = Host::mount(root.into());
    assert_eq!(host.runtime.transient_surfaces().len(), 2);
    let tree = host.runtime.tree();
    let button = tree
        .element_with_key(&"deferred layout button".into())
        .unwrap();
    assert_eq!(
        tree.element_bounds(button),
        Some(Rect::from_origin_size(
            Offset::new(90., 70.),
            Size::new(20., 20.)
        )),
    );
    host.tap(Offset::new(100., 80.));
    assert_eq!(taps.get(), 1);
    nested.hide();
    host.frame();
    assert_eq!(host.runtime.transient_surfaces().len(), 1);
    host.tap(Offset::new(100., 80.));
    assert_eq!(taps.get(), 1);
}

#[test]
fn a_dirty_popup_viewport_waits_for_updated_anchor_geometry() {
    use incular_widgets::{Align, Alignment, CustomScrollView, SliverToBoxAdapter};

    let extent = Rc::new(Cell::new(12.));
    let anchor_revision = Rc::new(Cell::new(0));
    let row_revision = Rc::new(Cell::new(0));
    let row_events = Rc::new(RefCell::new(Vec::new()));
    let anchor = Widget::stateful_layout_builder(anchor_revision.clone(), {
        let extent = extent.clone();
        move |_, _| SizedBox::square(extent.get()).into()
    });
    let content = portal(anchor).show(true).overlay_child_layout_builder({
        let (row_events, row_revision) = (row_events.clone(), row_revision.clone());
        move |_, info| {
            let events = row_events.clone();
            let revision = row_revision.clone();
            let row = Widget::stateful_layout_builder(row_revision.clone(), move |_, _| {
                events
                    .borrow_mut()
                    .push((revision.get(), info.anchor_rect.size));
                SizedBox::square(40.).into()
            });
            CustomScrollView::new([
                Box::new(SliverToBoxAdapter::new(row)) as Box<dyn incular_widgets::Sliver>
            ])
            .into()
        }
    });
    let root = Directionality::new(TextDirection::Ltr, Align::new(Alignment::TOP_LEFT, content));
    let mut host = Host::mount(root.into());
    assert_eq!(*row_events.borrow(), [(0, Size::new(12., 12.))]);
    extent.set(30.);
    anchor_revision.set(1);
    row_revision.set(1);
    host.frame();
    assert_eq!(
        *row_events.borrow(),
        [(0, Size::new(12., 12.)), (1, Size::new(30., 30.))]
    );
    assert!(!host.runtime.frame_requested());
}
