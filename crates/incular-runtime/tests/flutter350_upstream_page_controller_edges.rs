//! Retained PageView controller changes and deferred commands before layout.
use incular_animation::Curve;
use incular_config::Constraints;
use incular_core::{Rect, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, Directionality, PageController, PageView, Text, TextDirection, Widget, internal::Key,
};
use std::{cell::RefCell, rc::Rc, time::Duration};
fn show(c: Option<&PageController>) -> Widget {
    let pages = (0..3).map(|i| Widget::from(Text::new(i.to_string())).with_key(Key::Value(i)));
    let v = PageView::new(pages);
    let v = c.map_or(v.clone(), |c| v.controller(c.clone()));
    Directionality::new(TextDirection::Ltr, v).into()
}
fn frame(r: &mut Runtime) {
    r.run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}
fn mounted(c: Option<&PageController>) -> Runtime {
    let mut r = Runtime::new(show(c)).unwrap();
    frame(&mut r);
    r
}
fn replace(r: &mut Runtime, w: Widget) {
    let id = r.tree().root().unwrap();
    r.schedule_update(id, w).unwrap();
    frame(r);
}
fn bounds(r: &Runtime, k: u64) -> Option<Rect> {
    let t = r.tree();
    t.element_with_key(&Key::Value(k))
        .and_then(|e| t.element_bounds(e))
}
fn visible(r: &Runtime) -> Vec<u64> {
    (0..3)
        .filter(|&k| {
            bounds(r, k).is_some_and(|b| {
                b.origin.x < 800. && b.origin.x + b.size.width > 0. && b.size.width > 0.
            })
        })
        .collect()
}
fn drive(r: &mut Runtime, c: &PageController) -> Vec<Vec<u64>> {
    assert!(c.scroll_controller().has_clients());
    (0..3)
        .map(|p| {
            // Jumping to the page already shown is a valid no-op.
            let _ = c.jump_to_page(p);
            frame(r);
            visible(r)
        })
        .collect()
}
fn assert_owned(r: &mut Runtime, c: &PageController) {
    assert_eq!(drive(r, c), [vec![0], vec![1], vec![2]]);
}

fn assert_detached_does_not_move_view(r: &mut Runtime, controller: &PageController) {
    assert!(!controller.scroll_controller().has_clients());
    assert_eq!(controller.page(), None);
    let before = visible(r);
    for page in 0..3 {
        assert!(
            !controller.jump_to_page(page),
            "detached page {page} request"
        );
        frame(r);
        assert_eq!(visible(r), before);
    }
}

#[test]
fn adding_external_controller_to_controllerless_view_grants_page_control() {
    let mut r = mounted(None);
    let c = PageController::new();
    replace(&mut r, show(Some(&c)));
    assert_owned(&mut r, &c);
}
#[test]
fn previous_controller_loses_visual_authority_when_replaced() {
    let (a, b) = (PageController::new(), PageController::new());
    let mut r = mounted(Some(&a));
    assert_owned(&mut r, &a);
    replace(&mut r, show(Some(&b)));
    assert_detached_does_not_move_view(&mut r, &a);
    assert_owned(&mut r, &b);
}
#[test]
fn prior_external_controller_cannot_move_a_now_controllerless_view() {
    let c = PageController::new();
    let mut r = mounted(Some(&c));
    assert_owned(&mut r, &c);
    replace(&mut r, show(None));
    assert_detached_does_not_move_view(&mut r, &c);
}
#[test]
fn controllerless_page_view_can_rebuild_with_no_external_controller_again() {
    let mut r = mounted(None);
    assert_eq!(visible(&r), [0]);
    replace(&mut r, show(None));
    assert_eq!(visible(&r), [0]);
}
#[test]
fn page_getter_is_readable_from_a_child_builder_before_content_metrics_exist() {
    use incular_core::{
        InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
        PointerSampleMetadata, time::Instant,
    };
    use incular_runtime::Signal;
    use incular_widgets::{Column, Expanded, GestureDetector, SizedBox};

    const PENDING: u64 = 31;
    const READY: u64 = 32;
    const REBUILD: u64 = 33;
    let c = PageController::new();
    let values = Rc::new(RefCell::new(Vec::new()));
    let revision = Signal::new(0_u32);
    let root = Builder::new({
        let (c, values, revision) = (c.clone(), values.clone(), revision.clone());
        move |_| {
            let _ = revision.get();
            let child = Builder::new({
                let (c, values) = (c.clone(), values.clone());
                move |_| {
                    let page = c.page();
                    values.borrow_mut().push(page);
                    if page.is_some() {
                        Widget::from(Text::new("not empty")).with_key(Key::Value(READY))
                    } else {
                        Widget::from(Text::new("null")).with_key(Key::Value(PENDING))
                    }
                }
            });
            let trigger = GestureDetector::new(
                SizedBox::from_size(Size::new(80., 40.)).child(Text::new("Tap")),
            )
            .on_tap({
                let revision = revision.clone();
                move || revision.update(|count| *count += 1)
            });
            Directionality::new(
                TextDirection::Ltr,
                Column::new([
                    Expanded::new(PageView::new([child]).controller(c.clone())).into(),
                    Widget::from(trigger).with_key(Key::Value(REBUILD)),
                ]),
            )
            .into()
        }
    });
    let mut r = Runtime::new(root.into()).unwrap();
    frame(&mut r);
    assert_eq!(&*values.borrow(), &[None]);
    assert!(bounds(&r, PENDING).is_some());
    assert!(bounds(&r, READY).is_none());
    assert_eq!(c.page(), Some(0.));

    let trigger = bounds(&r, REBUILD).unwrap();
    let position = Offset::new(
        trigger.origin.x + trigger.size.width / 2.,
        trigger.origin.y + trigger.size.height / 2.,
    );
    let time = Instant::now();
    for (phase, buttons, elapsed_ms) in [
        (PointerPhase::Down, PRIMARY_POINTER_BUTTON, 0),
        (PointerPhase::Up, 0, 16),
    ] {
        r.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 0,
                kind: PointerDeviceKind::Touch,
                buttons,
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::EMPTY,
                phase,
                position,
            },
            time + Duration::from_millis(elapsed_ms),
        );
    }
    r.run_frame_at(
        Constraints::tight(Size::new(800., 600.)),
        time + Duration::from_millis(32),
    )
    .unwrap();
    assert_eq!(
        revision.get(),
        1,
        "the rendered trigger must receive the tap"
    );
    assert_eq!(&*values.borrow(), &[None, Some(0.)]);
    assert!(bounds(&r, PENDING).is_none());
    assert!(bounds(&r, READY).is_some());
    assert_eq!(c.page(), Some(0.));
}

#[test]
fn jump_and_animate_after_attachment_but_before_first_metrics_apply_page() {
    use std::cell::Cell;

    let actual = [false, true].map(|animated| {
        let attempted = Rc::new(Cell::new(None));
        let c = PageController::new().with_on_attach({
            let attempted = attempted.clone();
            move |position| {
                let page = PageController::from(position.clone());
                assert!(position.has_clients());
                assert_eq!(page.page(), None);
                let accepted = if animated {
                    page.animate_to_page(1, Duration::from_millis(50), Curve::EaseInBounce)
                } else {
                    page.jump_to_page(1)
                };
                attempted.set(Some(accepted));
            }
        });
        let mut r = Runtime::new(show(Some(&c))).unwrap();
        assert_eq!(attempted.get(), None);
        frame(&mut r);
        (attempted.get(), visible(&r), c.page())
    });
    assert_eq!(
        actual,
        [
            (Some(true), vec![1], Some(1.)),
            (Some(true), vec![1], Some(1.))
        ]
    );
}

fn issue(c: &PageController, animated: bool) -> bool {
    if animated {
        c.animate_to_page(2, Duration::from_millis(300), Curve::Ease)
    } else {
        c.jump_to_page(2)
    }
}

#[test]
fn reject_page_commands_when_two_live_views_share_a_controller() {
    use incular_widgets::{Column, Expanded};
    let observations = [false, true].map(|animated| {
        let c = PageController::new();
        let branches = [10, 20].map(|base| {
            Expanded::new(
                PageView::new((0..3).map(|i| {
                    Widget::from(Text::new(format!("page {base}/{i}")))
                        .with_key(Key::Value(base + i))
                }))
                .controller(c.clone()),
            )
        });
        let mut r =
            Runtime::new(Directionality::new(TextDirection::Ltr, Column::new(branches)).into())
                .unwrap();
        let initial = r.run_frame(Constraints::tight(Size::new(800., 600.)));
        if matches!(
            &initial,
            Err(incular_widgets::internal::TreeError::DuplicateScrollAttachment { .. })
        ) {
            // Incular rejects a duplicate owner at attachment; Flutter
            // accepts both attachments and rejects the later command.
            return false;
        }
        initial.unwrap();
        assert_eq!(bounds(&r, 10).unwrap().size, Size::new(800., 300.));
        assert_eq!(bounds(&r, 20).unwrap().size, Size::new(800., 300.));
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| issue(&c, animated)))
            .unwrap_or(false)
    });
    assert_eq!(observations, [false, false], "jump, animate accepted");
}
#[test]
fn reject_commands_while_unattached_and_allow_the_same_actions_when_attached() {
    use incular_core::time::Instant;
    let observations = [false, true].map(|animated| {
        let c = PageController::new();
        let mut r = mounted(None);
        let accepted = issue(&c, animated);
        assert_eq!(
            visible(&r),
            [0],
            "unattached controller must not move another viewport"
        );
        replace(&mut r, show(Some(&c)));
        let before = c.page();
        assert!(issue(&c, animated));
        let now = Instant::now();
        for i in 0..40 {
            r.run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                now + Duration::from_millis(i * 16),
            )
            .unwrap();
        }
        (accepted, before, c.page(), visible(&r))
    });
    assert_eq!(
        observations,
        [
            (false, Some(0.), Some(2.), vec![2]),
            (false, Some(0.), Some(2.), vec![2])
        ]
    );
}

#[test]
fn cold_default_page_view_does_not_materialize_or_report_full_offscreen_pages() {
    let pages =
        (0..3).map(|i| Widget::from(Text::new(format!("Page {i}"))).with_key(Key::Value(i)));
    let mut r =
        Runtime::new(Directionality::new(TextDirection::Ltr, PageView::new(pages)).into()).unwrap();
    frame(&mut r);
    let tree = r.tree();
    let actual = [0, 1, 2].map(|i| {
        let label = format!("Page {i}");
        (
            tree.element_with_key(&Key::Value(i)).is_some(),
            tree.semantics()
                .iter()
                .any(|(_, node)| node.label.as_deref() == Some(label.as_str())),
        )
    });
    assert_eq!(actual, [(true, true), (false, false), (false, false)]);
}

#[test]
fn controller_attachment_hooks_follow_the_live_position_across_rebuild_swap_and_remount() {
    let observed = Rc::new(RefCell::new(Vec::new()));
    let create = |name| {
        PageController::new()
            .with_on_attach({
                let observed = observed.clone();
                move |position| {
                    assert!(position.has_clients());
                    observed.borrow_mut().push((true, name));
                }
            })
            .with_on_detach({
                let observed = observed.clone();
                move |position| {
                    assert!(position.has_clients());
                    observed.borrow_mut().push((false, name));
                }
            })
    };
    let first = create("a");
    let second = create("b");
    let mut runtime = mounted(Some(&first));
    assert_eq!(&*observed.borrow(), &[(true, "a")]);
    replace(&mut runtime, show(Some(&first)));
    assert!(first.jump_to_page(1));
    frame(&mut runtime);
    assert_eq!(&*observed.borrow(), &[(true, "a")]);

    replace(&mut runtime, show(Some(&second)));
    assert!(!first.has_clients());
    assert_eq!(second.page(), Some(1.));
    assert_eq!(
        &*observed.borrow(),
        &[(true, "a"), (false, "a"), (true, "b")]
    );
    replace(
        &mut runtime,
        Directionality::new(TextDirection::Ltr, incular_widgets::SizedBox::shrink()).into(),
    );
    assert!(!second.has_clients());
    assert_eq!(
        &*observed.borrow(),
        &[(true, "a"), (false, "a"), (true, "b"), (false, "b")]
    );
    replace(&mut runtime, show(Some(&first)));
    assert_eq!(first.page(), Some(0.));
    assert_eq!(
        &*observed.borrow(),
        &[
            (true, "a"),
            (false, "a"),
            (true, "b"),
            (false, "b"),
            (true, "a")
        ]
    );
}

#[test]
fn covered_route_accepts_a_page_command_before_its_first_layout() {
    use incular_core::{Color, time::Instant};
    use incular_navigation::{Navigator, Route};
    use incular_rendering::PaintCommand;
    use incular_runtime::RouteOutlet;
    use incular_widgets::{SizedBox, Stack};

    const FIRST: Color = Color::rgba(53, 7, 29, 255);
    const SECOND: Color = Color::rgba(17, 192, 33, 255);
    let viewport = Constraints::tight(Size::new(800., 600.));

    for animated in [false, true] {
        let c = PageController::new();
        let page =
            |color, key| Widget::box_(Size::new(800., 600.), color).with_key(Key::Value(key));
        let bottom = Directionality::new(
            TextDirection::Ltr,
            PageView::new([page(FIRST, 901), page(SECOND, 902)]).controller(c.clone()),
        );
        let navigator = Navigator::new();
        let lower_id = navigator.push(Route::new("/pages", bottom));
        let upper_id = navigator.push(Route::new("/cover", SizedBox::shrink()));
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &navigator,
            &runtime.spawner().scope(),
        )));
        let mount = runtime.tree().root().unwrap();
        runtime
            .register_builder(mount, {
                let outlet = outlet.clone();
                move || Stack::new([outlet.borrow().widget()]).into()
            })
            .unwrap();
        let now = Instant::now();
        runtime.run_frame_at(viewport, now).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let (covered, _) =
            RouteOutlet::present_frame_at(&outlet, &mut runtime, viewport, now).unwrap();
        let paints = |list: &incular_rendering::DisplayList, expected| {
            list.commands().iter().any(|command| {
                matches!(command,
                PaintCommand::Rect { color, .. } if *color == expected)
            })
        };
        assert_eq!(navigator.current().unwrap().id, upper_id);
        assert!(!paints(&covered, FIRST) && !paints(&covered, SECOND));
        assert!(c.scroll_controller().has_clients());
        assert_eq!(c.page(), None, "covered route has no viewport dimension");
        assert!(
            if animated {
                c.animate_to_page(1, Duration::from_millis(50), Curve::EaseInBounce)
            } else {
                c.jump_to_page(1)
            },
            "a mounted but unlaid PageView accepts the pending command",
        );
        assert_eq!(c.page(), None);

        navigator.remove_route(upper_id).unwrap();
        let mut visible = covered;
        for step in 1..=12 {
            visible = RouteOutlet::present_frame_at(
                &outlet,
                &mut runtime,
                viewport,
                now + Duration::from_millis(step * 16),
            )
            .unwrap()
            .0;
        }
        assert_eq!(navigator.current().unwrap().id, lower_id);
        assert_eq!(c.page(), Some(1.));
        assert!(paints(&visible, SECOND) && !paints(&visible, FIRST));
    }
}

#[test]
fn covered_controller_handoff_keeps_the_position_and_transfers_authority_before_reveal() {
    use incular_core::{Color, time::Instant};
    use incular_navigation::{Navigator, Route};
    use incular_rendering::{DisplayList, PaintCommand};
    use incular_runtime::{RouteOutlet, Signal};
    use incular_widgets::{SizedBox, Stack};

    const COLORS: [Color; 3] = [
        Color::rgba(53, 7, 29, 255),
        Color::rgba(17, 192, 33, 255),
        Color::rgba(67, 11, 165, 255),
    ];
    let paints = |list: &DisplayList, expected| {
        list.commands().iter().any(|command| {
            matches!(command,
            PaintCommand::Rect { color, .. } if *color == expected)
        })
    };
    let viewport = Constraints::tight(Size::new(800., 600.));

    for (warm, override_target) in [(false, false), (false, true), (true, false)] {
        let events = Rc::new(RefCell::new(Vec::new()));
        let controller = |attach, detach| {
            PageController::new()
                .with_on_attach({
                    let events = events.clone();
                    move |_| events.borrow_mut().push(attach)
                })
                .with_on_detach({
                    let events = events.clone();
                    move |_| events.borrow_mut().push(detach)
                })
        };
        let first = controller("attach A", "detach A");
        let second = controller("attach B", "detach B").with_initial_page(2);
        let use_second = Signal::new(false);
        let content = Builder::new({
            let (first, second, use_second) = (first.clone(), second.clone(), use_second.clone());
            move |_| {
                let controller = if use_second.get() {
                    second.clone()
                } else {
                    first.clone()
                };
                Directionality::new(
                    TextDirection::Ltr,
                    PageView::new(COLORS.map(|color| Widget::box_(Size::new(800., 600.), color)))
                        .controller(controller),
                )
                .into()
            }
        });
        let navigator = Navigator::new();
        navigator.push(Route::new("/pages", content));
        let cover = || Route::new("/cover", SizedBox::shrink());
        let mut upper = (!warm).then(|| navigator.push(cover()));
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &navigator,
            &runtime.spawner().scope(),
        )));
        let root = runtime.tree().root().unwrap();
        runtime
            .register_builder(root, {
                let outlet = outlet.clone();
                move || Stack::new([outlet.borrow().widget()]).into()
            })
            .unwrap();
        let base = Instant::now();
        runtime.run_frame_at(viewport, base).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let mut step = 0;
        let mut frame = |runtime: &mut Runtime| {
            step += 1;
            RouteOutlet::present_frame_at(
                &outlet,
                runtime,
                viewport,
                base + Duration::from_millis(step * 16),
            )
            .unwrap()
            .0
        };

        frame(&mut runtime);
        assert_eq!(&*events.borrow(), &["attach A"]);
        assert_eq!(first.page(), warm.then_some(0.));
        assert!(first.jump_to_page(1));
        if warm {
            assert!(paints(&frame(&mut runtime), COLORS[1]));
            upper = Some(navigator.push(cover()));
        }
        let hidden = frame(&mut runtime);
        assert!(!COLORS.into_iter().any(|color| paints(&hidden, color)));

        use_second.set(true);
        frame(&mut runtime);
        assert_eq!(
            &*events.borrow(),
            &["attach A", "detach A", "attach B"],
            "warm={warm}"
        );
        assert!(!first.scroll_controller().has_clients());
        assert!(second.scroll_controller().has_clients());
        assert_eq!(second.page(), warm.then_some(1.));
        assert!(!first.jump_to_page(0));
        if override_target {
            assert!(second.jump_to_page(2));
        }
        navigator.remove_route(upper.unwrap()).unwrap();
        let revealed = frame(&mut runtime);
        let expected = if override_target { 2 } else { 1 };
        assert_eq!(second.page(), Some(expected as f32));
        assert!(paints(&revealed, COLORS[expected]));
    }
}
