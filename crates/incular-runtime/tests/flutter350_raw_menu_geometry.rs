use incular_config::Constraints;
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Rect, Size, Transform as Affine, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Column, GestureDetector, MenuController, Positioned, RawMenuAnchor, RawMenuAnchorGroup,
    RawMenuOverlayInfo, SizedBox, Stack, Transform, Widget, internal::Key,
};
use std::{cell::RefCell, rc::Rc};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const ANCHOR_SIZE: Size = Size {
    width: 100.,
    height: 20.,
};
const PANEL: Color = Color::rgba(10, 148, 21, 255);

fn scene(
    controller: &MenuController,
    log: &Rc<RefCell<Vec<RawMenuOverlayInfo>>>,
    tagged_panel: bool,
) -> Widget {
    let log = log.clone();
    RawMenuAnchor::new(controller.clone(), move |_, info| {
        log.borrow_mut().push(info.clone());
        if tagged_panel {
            Stack::new([Widget::from(
                Positioned::new(
                    Widget::box_(Size::new(200., 200.), PANEL).with_key(Key::from("panel")),
                )
                .left(info.anchor_rect.origin.x)
                .top(info.anchor_rect.origin.y),
            )])
            .into()
        } else {
            SizedBox::shrink().into()
        }
    })
    .child(
        Widget::from(
            GestureDetector::new(Widget::box_(ANCHOR_SIZE, Color::WHITE)).on_tap({
                let controller = controller.clone();
                move || controller.open(None)
            }),
        )
        .with_key(Key::from("anchor-button")),
    )
    .into()
}

fn frame(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
}

fn bounds(runtime: &Runtime, key: &str) -> Rect {
    runtime
        .tree()
        .element_bounds(runtime.tree().element_with_key(&Key::from(key)).unwrap())
        .unwrap()
}

fn open_with_tap(runtime: &mut Runtime) {
    let rect = bounds(runtime, "anchor-button");
    let point = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
    for (phase, buttons) in [
        (PointerPhase::Down, PRIMARY_POINTER_BUTTON),
        (PointerPhase::Up, 0),
    ] {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 0,
                kind: PointerDeviceKind::Touch,
                buttons,
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
                phase,
                position: point,
            },
            Instant::now(),
        );
    }
    frame(runtime);
}

#[test]
fn overlay_layout_info_can_place_content_at_the_real_anchor_corner() {
    let menu = MenuController::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = Runtime::new(Center::new(scene(&menu, &log, true)).into()).unwrap();
    frame(&mut runtime);
    assert!(log.borrow().is_empty());
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("panel"))
            .is_none()
    );

    open_with_tap(&mut runtime);
    assert!(menu.is_open());
    let anchor = bounds(&runtime, "anchor-button");
    assert_eq!(
        runtime.tree().transient_surfaces()[0].presentation,
        incular_config::TransientPresentation::Auto,
        "menus without a measured overlay remain eligible for native presentation",
    );
    let log = log.borrow();
    let info = log.last().unwrap();
    assert_eq!(info.anchor_rect, anchor);
    assert_eq!(info.overlay_size, VIEW);
    assert_eq!(
        bounds(&runtime, "panel"),
        Rect::from_origin_size(anchor.origin, Size::new(200., 200.))
    );
}

#[test]
fn overlay_info_transforms_the_anchor_before_publishing_it() {
    let menu = MenuController::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    let transform = Affine::translation(Offset::new(-50., 50.)).then(Affine::scale(1.2));
    let mut runtime =
        Runtime::new(Center::new(Transform::new(transform, scene(&menu, &log, false))).into())
            .unwrap();
    frame(&mut runtime);
    menu.open(None);
    frame(&mut runtime);
    let physical = bounds(&runtime, "anchor-button");
    let actual = log.borrow().last().unwrap().anchor_rect;
    assert_eq!(actual, physical);
    for (observed, expected) in [
        (actual.origin.x, 300.),
        (actual.origin.y, 340.),
        (actual.size.width, 120.),
        (actual.size.height, 24.),
    ] {
        assert!((observed - expected).abs() < 0.0002, "{actual:?}");
    }
}

#[test]
fn moving_a_retained_anchor_updates_its_open_overlay_geometry() {
    let menu = MenuController::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    let anchor = scene(&menu, &log, false).with_key(Key::from("retained-menu"));
    let path = |extra: bool| {
        let mut children = Vec::new();
        if extra {
            children.push(Widget::from(SizedBox::new().width(100.).height(100.)));
        }
        children.push(anchor.clone());
        Widget::from(Center::new(Column::new(children)))
    };
    let mut runtime = Runtime::new(path(true)).unwrap();
    frame(&mut runtime);
    open_with_tap(&mut runtime);
    let before = bounds(&runtime, "anchor-button");
    assert_eq!(log.borrow().last().unwrap().anchor_rect, before);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, path(false)).unwrap();
    frame(&mut runtime);
    let after = bounds(&runtime, "anchor-button");
    assert_eq!(log.borrow().last().unwrap().anchor_rect, after);
    assert_eq!(before.origin.y - after.origin.y, 100.);
    assert!(menu.is_open());
}

#[test]
fn opening_a_zero_area_menu_remains_safe() {
    let menu = MenuController::new();
    let anchor = RawMenuAnchor::new(menu.clone(), |_, _| {
        Widget::box_(Size::new(30., 20.), PANEL)
    });
    let mut runtime = Runtime::new(Center::new(anchor).into()).unwrap();
    let zero = Constraints::tight(Size::ZERO);
    runtime.run_frame(zero).unwrap();
    assert_eq!(
        runtime
            .tree()
            .element_bounds(runtime.tree().root().unwrap())
            .unwrap()
            .size,
        Size::ZERO
    );
    menu.open(None);
    runtime.run_frame(zero).unwrap();
    assert!(menu.is_open());
}

#[test]
fn a_zero_area_group_cannot_open_itself_and_remains_safe() {
    let menu = MenuController::new();
    let group = RawMenuAnchorGroup::new(menu.clone(), Widget::box_(Size::new(30., 20.), PANEL));
    let mut runtime = Runtime::new(Center::new(group).into()).unwrap();
    let zero = Constraints::tight(Size::ZERO);
    runtime.run_frame(zero).unwrap();
    assert_eq!(
        runtime
            .tree()
            .element_bounds(runtime.tree().root().unwrap())
            .unwrap()
            .size,
        Size::ZERO
    );
    menu.open(None);
    runtime.run_frame(zero).unwrap();
    assert!(!menu.is_open());
}

#[test]
fn nested_menu_surface_uses_the_roots_overlay_choice_instead_of_its_own() {
    for root_uses_root_overlay in [false, true] {
        let root = MenuController::new();
        let child = MenuController::new();
        let content: Widget = RawMenuAnchor::new(child.clone(), |_, _| {
            Widget::box_(Size::new(70., 30.), PANEL)
        })
        .use_root_overlay(!root_uses_root_overlay)
        .child(Widget::box_(ANCHOR_SIZE, Color::WHITE))
        .into();
        let main = RawMenuAnchor::new(root.clone(), move |_, _| content.clone())
            .use_root_overlay(root_uses_root_overlay)
            .child(Widget::box_(ANCHOR_SIZE, Color::WHITE));
        let mut runtime = Runtime::new(Center::new(main).into()).unwrap();
        frame(&mut runtime);
        root.open(None);
        frame(&mut runtime);
        let first = runtime.tree().transient_surfaces()[0].id;
        child.open(None);
        frame(&mut runtime);
        let surfaces = runtime.tree().transient_surfaces();
        assert_eq!(surfaces.len(), 2);
        let nested = surfaces.iter().find(|entry| entry.id != first).unwrap();
        assert_eq!(
            nested.parent,
            (!root_uses_root_overlay).then_some(first),
            "root uses root overlay: {root_uses_root_overlay}"
        );
    }
}

#[test]
fn menu_and_submenu_render_and_hit_in_the_same_selected_overlay() {
    use incular_config::TransientPresentation;
    use incular_navigation::Overlay;
    use incular_rendering::PaintCommand;
    use incular_widgets::TapRegion;
    use std::cell::Cell;

    let inner_origin = Offset::new(40., 50.);
    let inner_size = Size::new(160., 110.);
    let anchor_origin = inner_origin + Offset::new(20., 25.);
    let submenu_origin = anchor_origin + Offset::new(15., 30.);
    let item_offset = Offset::new(120., 15.);
    let item_origin = submenu_origin + item_offset;
    let inside = item_origin + Offset::new(4., 5.);
    let outside = item_origin + Offset::new(6., 5.);

    for use_root_overlay in [false, true] {
        let menu = MenuController::new();
        let submenu = MenuController::new();
        let main_info = Rc::new(Cell::new(None));
        let submenu_info = Rc::new(Cell::new(None));
        let item_taps = Rc::new(Cell::new(0));
        let child = RawMenuAnchor::new(submenu.clone(), {
            let log = submenu_info.clone();
            let item_taps = item_taps.clone();
            move |_, info| {
                log.set(Some((info.overlay_size, info.anchor_rect)));
                let local = info.anchor_rect.origin + item_offset;
                let hits = item_taps.clone();
                let item = GestureDetector::new(Widget::box_(Size::new(20., 15.), PANEL))
                    .on_tap(move || hits.set(hits.get() + 1));
                let item = TapRegion::new(item).group_id(info.tap_region_group_id.clone());
                let item = Widget::from(item).with_key(Key::from("submenu-item"));
                Stack::new([Positioned::new(item).left(local.x).top(local.y)]).into()
            }
        })
        .use_root_overlay(!use_root_overlay)
        .child(Widget::from(
            GestureDetector::new(Widget::box_(Size::new(45., 20.), Color::WHITE)).on_tap({
                let submenu = submenu.clone();
                move || submenu.open(None)
            }),
        ));
        let child = Widget::from(child);
        let anchor = RawMenuAnchor::new(menu.clone(), {
            let log = main_info.clone();
            move |_, info| {
                log.set(Some((info.overlay_size, info.anchor_rect)));
                let local = info.anchor_rect.origin + Offset::new(15., 30.);
                Stack::new([Positioned::new(child.clone()).left(local.x).top(local.y)]).into()
            }
        })
        .use_root_overlay(use_root_overlay)
        .child(Widget::box_(ANCHOR_SIZE, Color::WHITE));
        let inner = SizedBox::new()
            .width(inner_size.width)
            .height(inner_size.height)
            .child(Overlay::wrap(Stack::new([Positioned::new(anchor)
                .left(20.)
                .top(25.)])));
        let scene = Overlay::wrap(Stack::new([Positioned::new(inner)
            .left(inner_origin.x)
            .top(inner_origin.y)]));
        let mut runtime = Runtime::new(scene).unwrap();
        frame(&mut runtime);
        assert!(main_info.get().is_none() && submenu_info.get().is_none());
        menu.open(None);
        frame(&mut runtime);
        let tap = |runtime: &mut Runtime, position, pointer| {
            for (phase, buttons) in [
                (PointerPhase::Down, PRIMARY_POINTER_BUTTON),
                (PointerPhase::Up, 0),
            ] {
                let _ = runtime.handle_input_at(
                    InputEvent::PointerWithMetadata {
                        pointer,
                        device: 0,
                        kind: PointerDeviceKind::Touch,
                        buttons,
                        button: Some(PRIMARY_POINTER_BUTTON),
                        sample: PointerSampleMetadata::default(),
                        phase,
                        position,
                    },
                    Instant::now(),
                );
            }
            frame(runtime);
        };
        tap(&mut runtime, submenu_origin + Offset::new(5., 5.), 1);
        assert!(menu.is_open() && submenu.is_open());
        let (overlay_size, overlay_origin) = if use_root_overlay {
            (VIEW, Offset::ZERO)
        } else {
            (inner_size, inner_origin)
        };
        assert_eq!(
            main_info.get(),
            Some((
                overlay_size,
                Rect::from_origin_size(anchor_origin - overlay_origin, ANCHOR_SIZE)
            ))
        );
        assert_eq!(
            submenu_info.get(),
            Some((
                overlay_size,
                Rect::from_origin_size(submenu_origin - overlay_origin, Size::new(45., 20.))
            ))
        );
        let surfaces = runtime.tree().transient_surfaces();
        assert_eq!(surfaces.len(), 2);
        assert!(
            surfaces
                .iter()
                .all(|s| s.presentation == TransientPresentation::Overlay)
        );
        assert_eq!(bounds(&runtime, "submenu-item").origin, item_origin);
        // The item crosses the inner overlay's right edge at x = 200.
        // Compare actual paint clips and pointer delivery on either side.
        let list = runtime.run_frame(Constraints::tight(VIEW)).unwrap().0;
        let mut transforms = vec![Affine::IDENTITY];
        let mut clips = Vec::new();
        let mut painted = Vec::new();
        for command in list.expanded().commands() {
            match command {
                PaintCommand::PushTransform { transform } => {
                    transforms.push(transforms.last().unwrap().then(*transform));
                }
                PaintCommand::PopTransform => {
                    transforms.pop();
                }
                PaintCommand::PushClip { rect } => {
                    clips.push(transforms.last().unwrap().transform_rect_bbox(*rect));
                }
                PaintCommand::PopClip => {
                    clips.pop();
                }
                PaintCommand::Rect { rect, color } if *color == PANEL => {
                    let world = transforms.last().unwrap().transform_rect_bbox(*rect);
                    painted.push(
                        [inside, outside].map(|p| {
                            world.contains(p) && clips.iter().all(|clip| clip.contains(p))
                        }),
                    );
                }
                _ => {}
            }
        }
        assert_eq!(painted, [[true, use_root_overlay]]);
        tap(&mut runtime, inside, 2);
        assert_eq!(item_taps.get(), 1);
        tap(&mut runtime, outside, 3);
        assert_eq!(item_taps.get(), 1 + u32::from(use_root_overlay));
    }
}

#[test]
fn an_open_nested_surface_retargets_when_its_root_changes_overlay_choice() {
    let root = MenuController::new();
    let child = MenuController::new();
    let panel: Widget = RawMenuAnchor::new(child.clone(), |_, _| {
        Widget::box_(Size::new(50., 20.), PANEL)
    })
    .child(Widget::box_(ANCHOR_SIZE, Color::WHITE))
    .into();
    let scene = |use_root_overlay| {
        let panel = panel.clone();
        Widget::from(Center::new(
            RawMenuAnchor::new(root.clone(), move |_, _| panel.clone())
                .use_root_overlay(use_root_overlay)
                .child(Widget::box_(ANCHOR_SIZE, Color::WHITE)),
        ))
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    frame(&mut runtime);
    root.open(None);
    frame(&mut runtime);
    child.open(None);
    frame(&mut runtime);
    let initial = runtime.tree().transient_surfaces();
    assert_eq!(initial.len(), 2);
    assert_eq!(
        initial
            .iter()
            .filter(|entry| entry.parent.is_some())
            .count(),
        1
    );

    let widget_root = runtime.tree().root().unwrap();
    runtime.schedule_update(widget_root, scene(true)).unwrap();
    frame(&mut runtime);
    let updated = runtime.tree().transient_surfaces();
    assert!(root.is_open() && child.is_open());
    assert_eq!(updated.len(), 2);
    assert!(updated.iter().all(|entry| entry.parent.is_none()));
}

#[test]
fn transformed_anchors_do_not_transform_their_overlay_controls_again() {
    use incular_rendering::PaintCommand;
    use std::cell::Cell;
    let menu = MenuController::new();
    let hits = Rc::new(Cell::new(0));
    let published = Rc::new(Cell::new(None));
    let panel_key = Key::from("absolute-preview-panel");
    let expected = Rect::from_origin_size(Offset::new(380., 405.), Size::new(200., 40.));
    let anchor = RawMenuAnchor::new(menu.clone(), {
        let hits = hits.clone();
        let key = panel_key.clone();
        let published = published.clone();
        move |_, info| {
            published.set(Some(info.anchor_rect));
            let target = info.anchor_rect.origin + Offset::new(80., 65.);
            let hits = hits.clone();
            let item = Widget::from(
                GestureDetector::new(Widget::box_(Size::new(200., 40.), PANEL))
                    .on_tap(move || hits.set(hits.get() + 1)),
            )
            .with_key(key.clone());
            Stack::new([Widget::from(
                Positioned::new(item).left(target.x).top(target.y),
            )])
            .into()
        }
    })
    .child(
        Widget::from(SizedBox::new().width(100.).height(20.))
            .with_key(Key::from("transformed-anchor")),
    );
    let transform = Affine::translation(Offset::new(-50., 50.)).then(Affine::scale(1.2));
    let mut runtime = Runtime::new(Center::new(Transform::new(transform, anchor)).into()).unwrap();
    frame(&mut runtime);
    menu.open(None);
    let list = runtime.run_frame(Constraints::tight(VIEW)).unwrap().0;
    let mut matrices = vec![Affine::IDENTITY];
    let mut panels = Vec::new();
    for command in list.expanded().commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                matrices.push(matrices.last().unwrap().then(*transform));
            }
            PaintCommand::PopTransform => {
                matrices.pop();
            }
            PaintCommand::Rect { rect, color } if *color == PANEL => {
                panels.push(matrices.last().unwrap().transform_rect_bbox(*rect));
            }
            _ => {}
        }
    }
    let observed = bounds(&runtime, "absolute-preview-panel");
    assert_eq!(panels.len(), 1);
    let anchor = bounds(&runtime, "transformed-anchor");
    assert_eq!(published.get(), Some(anchor));
    assert_eq!(anchor.origin, Offset::new(300., 340.));
    for actual in [observed, panels[0]] {
        assert!(
            (actual.origin.x - expected.origin.x).abs()
                + (actual.origin.y - expected.origin.y).abs()
                < 0.0002,
            "{actual:?}"
        );
        assert!(
            (actual.size.width - expected.size.width).abs() < 0.0002,
            "{actual:?}"
        );
        assert!(
            (actual.size.height - expected.size.height).abs() < 0.0002,
            "{actual:?}"
        );
    }
    let position = expected.origin + Offset::new(195., 5.);
    for (phase, buttons) in [
        (PointerPhase::Down, PRIMARY_POINTER_BUTTON),
        (PointerPhase::Up, 0),
    ] {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 0,
                kind: PointerDeviceKind::Touch,
                buttons,
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
                phase,
                position,
            },
            Instant::now(),
        );
    }
    assert_eq!(hits.get(), 1);
}

#[test]
fn a_group_panel_is_a_transparent_host_for_its_padded_content_geometry() {
    use incular_config::EdgeInsets;
    use incular_widgets::{
        Align, Alignment, Directionality, MainAxisSize, Padding, Row, TextDirection,
    };
    let panel = Widget::from(Padding::new(
        EdgeInsets::all(8.),
        Row::new([
            Widget::box_(Size::new(100., 100.), Color::WHITE),
            Widget::box_(Size::new(100., 100.), PANEL),
        ])
        .main_axis_size(MainAxisSize::Min),
    ))
    .with_key(Key::from("group-panel"));
    let group = RawMenuAnchorGroup::new(MenuController::new(), panel);
    let mut runtime = Runtime::new(
        Directionality::new(TextDirection::Ltr, Align::new(Alignment::TOP_LEFT, group)).into(),
    )
    .unwrap();
    frame(&mut runtime);
    assert_eq!(
        bounds(&runtime, "group-panel"),
        Rect::from_origin_size(Offset::ZERO, Size::new(216., 116.)),
    );
}

#[cfg(debug_assertions)]
#[test]
fn mounted_raw_menu_anchor_and_group_report_their_public_diagnostics() {
    use incular_core::DiagnosticLevel;
    use incular_widgets::FocusNode;

    let controller = MenuController::new();
    let builds = Rc::new(std::cell::Cell::new(0));
    let anchor = RawMenuAnchor::new(controller.clone(), {
        let builds = builds.clone();
        move |_, _| {
            builds.set(builds.get() + 1);
            SizedBox::shrink().into()
        }
    })
    .child(SizedBox::square(30.))
    .child_focus_node(FocusNode::new());
    let diagnostic = anchor.diagnostics();
    let mut runtime = Runtime::new(anchor.into()).unwrap();
    frame(&mut runtime);
    assert_eq!(builds.get(), 0);
    controller.open(None);
    frame(&mut runtime);
    assert!(controller.is_open());
    assert!(builds.get() > 0);
    assert_eq!(
        diagnostic
            .properties()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["has focusNode", "use nearest overlay"],
    );
    assert_eq!(
        diagnostic.properties()[0].node_type(),
        "ObjectFlagProperty<FocusNode>"
    );
    assert_eq!(diagnostic.properties()[1].node_type(), "FlagProperty");

    let group = RawMenuAnchorGroup::new(MenuController::new(), SizedBox::square(30.));
    let diagnostic = group.diagnostics();
    let mut runtime = Runtime::new(group.into()).unwrap();
    frame(&mut runtime);
    assert_eq!(
        diagnostic
            .properties()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["has controller"],
    );
    assert_eq!(
        diagnostic.properties()[0].node_type(),
        "ObjectFlagProperty<MenuController>"
    );

    let control = RawMenuAnchor::new(MenuController::new(), |_, _| SizedBox::shrink().into())
        .use_root_overlay(true);
    assert_eq!(
        control
            .diagnostics()
            .to_string_shallow(DiagnosticLevel::Info),
        "RawMenuAnchor(use root overlay)",
    );
}

#[test]
fn the_open_raw_menu_panel_keeps_its_caller_supplied_clip_during_update() {
    use incular_config::Clip;
    use incular_rendering::{ClipCoverage, PaintCommand};
    use incular_widgets::{BorderRadius, BoxDecoration, Container, internal::RenderKind};

    let controller = MenuController::new();
    // The helper's default is not a property of RawMenuAnchor.
    let scene = |clip: Option<Clip>| -> Widget {
        RawMenuAnchor::new(controller.clone(), move |_, info| {
            let panel = Container::new()
                .width(120.)
                .height(40.)
                .decoration(
                    BoxDecoration::new()
                        .color(PANEL)
                        .border_radius(BorderRadius::circular(7.)),
                )
                .clip_behavior(clip.unwrap_or(Clip::AntiAlias))
                .child(Widget::box_(Size::new(120., 40.), Color::WHITE));
            Stack::new([
                Positioned::new(Widget::from(panel).with_key("live clip panel"))
                    .left(info.anchor_rect.origin.x)
                    .top(info.anchor_rect.origin.y + 25.),
            ])
            .into()
        })
        .child(SizedBox::square(25.))
        .into()
    };
    let mut runtime = Runtime::new(scene(None)).unwrap();
    frame(&mut runtime);
    controller.open(None);
    let (paint, _) = runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    assert!(controller.is_open());
    let panel = runtime
        .tree()
        .element_with_key(&Key::from("live clip panel"))
        .unwrap();
    let check = |runtime: &Runtime, paint: &incular_rendering::DisplayList, expected, coverage| {
        let tree = runtime.tree();
        assert_eq!(
            tree.element_with_key(&Key::from("live clip panel")),
            Some(panel)
        );
        let mut stack = vec![panel];
        let mut observed = Vec::new();
        while let Some(id) = stack.pop() {
            if let Some(render) = tree.render_id(id)
                && let Some(RenderKind::ClipPath { clip_behavior, .. }) =
                    tree.render_object_kind(render)
            {
                observed.push(*clip_behavior);
            }
            stack.extend(tree.children(id).unwrap_or_default().iter().copied());
        }
        assert_eq!(observed, [expected]);
        assert!(paint.expanded().commands().iter().any(|command| matches!(
            command,
            PaintCommand::PushClipRRect { rrect, coverage: actual, .. }
                if *actual == coverage && rrect.radii.top_left == 7.
        )));
        assert!(
            !paint
                .expanded()
                .commands()
                .iter()
                .any(|command| matches!(command, PaintCommand::Border { .. }))
        );
    };
    check(&runtime, &paint, Clip::AntiAlias, ClipCoverage::AntiAlias);

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(Some(Clip::HardEdge)))
        .unwrap();
    let (paint, _) = runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    assert!(controller.is_open());
    check(&runtime, &paint, Clip::HardEdge, ClipCoverage::HardEdge);
}

#[test]
fn a_custom_menu_controller_reaches_the_same_live_panel_once_per_override() {
    use incular_widgets::{
        Builder, MenuControllerClose, MenuControllerDelegate, MenuControllerOpen,
    };
    use std::cell::Cell;

    struct CustomController {
        open_calls: Rc<Cell<u32>>,
        close_calls: Rc<Cell<u32>>,
    }
    impl MenuControllerDelegate for CustomController {
        fn open(&self, request: MenuControllerOpen<'_>) {
            self.open_calls.set(self.open_calls.get() + 1);
            request.proceed();
        }

        fn close(&self, request: MenuControllerClose<'_>) {
            self.close_calls.set(self.close_calls.get() + 1);
            request.proceed();
        }
    }

    let opens = Rc::new(Cell::new(0));
    let closes = Rc::new(Cell::new(0));
    let controller = MenuController::with_delegate(CustomController {
        open_calls: opens.clone(),
        close_calls: closes.clone(),
    });
    let inherited = Rc::new(RefCell::new(None));
    let panel = Key::from("a custom controller panel");
    let widget = RawMenuAnchor::new(controller.clone(), {
        let panel = panel.clone();
        move |_, _| Widget::box_(Size::new(60., 20.), PANEL).with_key(panel.clone())
    })
    .child(Builder::new({
        let inherited = inherited.clone();
        move |context| {
            inherited.replace(MenuController::maybe_of(context));
            SizedBox::square(25.).into()
        }
    }));
    let mut runtime = Runtime::new(widget.into()).unwrap();
    frame(&mut runtime);
    assert!(runtime.tree().element_with_key(&panel).is_none());
    assert_eq!((opens.get(), closes.get()), (0, 0));

    controller.open(None);
    frame(&mut runtime);
    assert!(controller.is_open());
    assert_eq!((opens.get(), closes.get()), (1, 0));
    assert!(runtime.tree().element_with_key(&panel).is_some());

    let inherited = inherited.borrow().clone().expect("nearest controller");
    assert!(inherited == controller);
    inherited.close();
    frame(&mut runtime);
    assert!(!controller.is_open());
    assert_eq!((opens.get(), closes.get()), (1, 1));
    assert!(runtime.tree().element_with_key(&panel).is_none());
}

#[test]
fn a_menu_delegate_can_replace_the_open_position_or_consume_a_close_request() {
    use incular_widgets::{MenuControllerClose, MenuControllerDelegate, MenuControllerOpen};
    use std::cell::Cell;

    let requested = Offset::new(2., 3.);
    let resolved = Offset::new(8., 9.);
    struct OverridePosition {
        requested: Offset,
        resolved: Offset,
        allow_close: Rc<Cell<bool>>,
    }
    impl MenuControllerDelegate for OverridePosition {
        fn open(&self, request: MenuControllerOpen<'_>) {
            assert_eq!(request.position(), Some(self.requested));
            request.proceed_at(Some(self.resolved));
        }

        fn close(&self, request: MenuControllerClose<'_>) {
            if self.allow_close.get() {
                request.proceed();
            }
        }
    }

    let allow_close = Rc::new(Cell::new(false));
    let controller = MenuController::with_delegate(OverridePosition {
        requested,
        resolved,
        allow_close: allow_close.clone(),
    });
    let observed = Rc::new(Cell::new(None));
    let close_callbacks = Rc::new(Cell::new(0));
    let widget = RawMenuAnchor::new(controller.clone(), {
        let observed = observed.clone();
        move |_, info| {
            observed.set(info.position);
            SizedBox::square(20.).into()
        }
    })
    .on_close_requested({
        let close_callbacks = close_callbacks.clone();
        move |hide| {
            close_callbacks.set(close_callbacks.get() + 1);
            hide();
        }
    })
    .child(SizedBox::square(25.));
    let mut runtime = Runtime::new(widget.into()).unwrap();
    frame(&mut runtime);
    controller.open(Some(requested));
    frame(&mut runtime);
    assert!(controller.is_open());
    assert_eq!(observed.get(), Some(resolved));
    controller.close();
    frame(&mut runtime);
    assert!(controller.is_open());
    assert_eq!(close_callbacks.get(), 0);
    allow_close.set(true);
    controller.close();
    frame(&mut runtime);
    assert!(!controller.is_open());
    assert_eq!(close_callbacks.get(), 1);
}
