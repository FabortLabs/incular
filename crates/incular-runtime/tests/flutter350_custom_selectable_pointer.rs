//! Mounted custom selectable counterparts to widgets/selectable_region_test.dart.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{Constraints, TargetPlatform};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Rect, Size, time::Instant,
};
use incular_rendering::LayerLink;
use incular_runtime::Runtime;
use incular_widgets::{
    FocusNode, Selectable, SelectableSurface, SelectedContent, SelectedContentRange,
    SelectionAreaController, SelectionDetails, SelectionEvent, SelectionGeometry,
    SelectionHandleType, SelectionPoint, SelectionResult, SelectionStatus, SizedBox, Widget,
};

const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};
const DOWN: Offset = Offset::new(200., 200.);
const MOVE: Offset = Offset::new(200., 100.);
const END: Offset = Offset::new(100., 100.);

#[derive(Default)]
struct Spy {
    events: RefCell<Vec<SelectionEvent>>,
    status: Cell<SelectionStatus>,
    keep_handle_geometry: Cell<bool>,
    pending_edges: Cell<u32>,
    pending_end_edges_only: Cell<bool>,
    next_start_point: Cell<Option<Offset>>,
    selection_rect_override: Cell<Option<Rect>>,
    selected_payload: RefCell<Option<String>>,
    next_vertical_end: Cell<Option<Offset>>,
    endpoints: Cell<[Option<SelectionPoint>; 2]>,
    links: RefCell<[Option<LayerLink>; 2]>,
}

impl Selectable for Spy {
    fn dispatch_selection_event(&self, event: SelectionEvent) -> SelectionResult {
        self.events.borrow_mut().push(event);
        if let SelectionEvent::CharacterEdgeUpdate { is_end, .. }
        | SelectionEvent::WordEdgeUpdate { is_end, .. } = event
            && (is_end || !self.pending_end_edges_only.get())
        {
            let pending = self.pending_edges.get();
            if pending > 0 {
                self.pending_edges.set(pending - 1);
                return SelectionResult::Pending;
            }
        }
        self.status.set(match event {
            SelectionEvent::Clear => SelectionStatus::None,
            SelectionEvent::CharacterEdgeUpdate { .. } if self.keep_handle_geometry.get() => {
                self.status.get()
            }
            SelectionEvent::CharacterEdgeUpdate { .. } => SelectionStatus::Collapsed,
            _ => SelectionStatus::Uncollapsed,
        });
        if matches!(
            event,
            SelectionEvent::CharacterEdgeUpdate { is_end: false, .. }
        ) && let Some(position) = self.next_start_point.take()
        {
            let mut points = self.endpoints.get();
            if let Some(point) = &mut points[0] {
                point.local_position = position;
            }
            self.endpoints.set(points);
        }
        if matches!(
            event,
            SelectionEvent::DirectionallyExtend { is_end: true, .. }
        ) && let Some(position) = self.next_vertical_end.take()
        {
            let mut points = self.endpoints.get();
            if let Some(point) = &mut points[1] {
                point.local_position = position;
            }
            self.endpoints.set(points);
        }
        SelectionResult::End
    }

    fn selection_details(&self) -> SelectionDetails {
        let status = self.status.get();
        SelectionDetails {
            range: match status {
                SelectionStatus::None => None,
                SelectionStatus::Collapsed => Some(SelectedContentRange::new(3, 3)),
                SelectionStatus::Uncollapsed => Some(SelectedContentRange::new(2, 6)),
            },
            status,
            geometry: SelectionGeometry {
                status,
                has_content: true,
                selection_rects: if status == SelectionStatus::Uncollapsed {
                    self.selection_rect_override.get().into_iter().collect()
                } else {
                    Vec::new()
                },
                start_selection_point: (status == SelectionStatus::Uncollapsed)
                    .then(|| self.endpoints.get()[0])
                    .flatten(),
                end_selection_point: (status == SelectionStatus::Uncollapsed)
                    .then(|| self.endpoints.get()[1])
                    .flatten(),
                ..Default::default()
            },
        }
    }

    fn selected_content(&self) -> Option<SelectedContent> {
        match self.status.get() {
            SelectionStatus::None => None,
            SelectionStatus::Collapsed => Some(SelectedContent::new("")),
            SelectionStatus::Uncollapsed => Some(SelectedContent::new(
                self.selected_payload.borrow().as_deref().unwrap_or("word"),
            )),
        }
    }
    fn push_handle_layers(&self, start: Option<LayerLink>, end: Option<LayerLink>) {
        self.links.replace([start, end]);
    }
}

struct Mounted {
    runtime: Runtime,
    at: Instant,
    spy: Rc<Spy>,
    focus: FocusNode,
    controller: SelectionAreaController,
}

impl Mounted {
    fn new() -> Self {
        Self::with_layout(600., Widget::from)
    }

    fn with_layout(height: f32, layout: impl FnOnce(SelectableSurface) -> Widget) -> Self {
        let at = Instant::now();
        let spy = Rc::new(Spy::default());
        let focus = FocusNode::new();
        let surface =
            SelectableSurface::new(SizedBox::new().width(800.).height(height), spy.clone())
                .platform(TargetPlatform::Android)
                .focus_node(focus.clone());
        let controller = surface.controller().clone();
        let mut runtime = Runtime::new(layout(surface)).unwrap();
        runtime.set_text_target_platform(TargetPlatform::Android);
        let mut mounted = Self {
            runtime,
            at,
            spy,
            focus,
            controller,
        };
        mounted.frame(0);
        mounted
    }

    fn frame(&mut self, millis: u64) {
        self.runtime
            .run_frame_at(
                Constraints::tight(SIZE),
                self.at + Duration::from_millis(millis),
            )
            .unwrap();
    }

    fn event(
        &mut self,
        kind: PointerDeviceKind,
        phase: PointerPhase,
        position: Offset,
        millis: u64,
    ) {
        self.contact(1, kind, phase, position, millis);
    }

    fn contact(
        &mut self,
        pointer: u64,
        kind: PointerDeviceKind,
        phase: PointerPhase,
        position: Offset,
        millis: u64,
    ) {
        self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer,
                device: 1,
                kind,
                phase,
                position,
                buttons: if matches!(phase, PointerPhase::Down | PointerPhase::Move) {
                    PRIMARY_POINTER_BUTTON
                } else {
                    0
                },
                button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                    .then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
            },
            self.at + Duration::from_millis(millis),
        );
    }

    fn secondary_click(&mut self, at: Offset, millis: u64) {
        use incular_core::SECONDARY_POINTER_BUTTON;
        for (phase, dt) in [(PointerPhase::Down, 0), (PointerPhase::Up, 32)] {
            self.runtime.handle_input_at(
                InputEvent::PointerWithMetadata {
                    pointer: 1,
                    device: 1,
                    kind: PointerDeviceKind::Mouse,
                    phase,
                    position: at,
                    buttons: if phase == PointerPhase::Down {
                        SECONDARY_POINTER_BUTTON
                    } else {
                        0
                    },
                    button: Some(SECONDARY_POINTER_BUTTON),
                    sample: Default::default(),
                },
                self.at + Duration::from_millis(millis + dt),
            );
            self.frame(millis + dt + 16);
        }
    }

    fn take(&self) -> Vec<SelectionEvent> {
        self.spy.events.take()
    }
}

fn edge(position: Offset, is_end: bool) -> SelectionEvent {
    SelectionEvent::CharacterEdgeUpdate { position, is_end }
}

#[test]
fn mouse_drag_sends_start_and_end_then_only_updates_the_end() {
    use PointerDeviceKind::Mouse;
    let mut mounted = Mounted::new();
    mounted.event(Mouse, PointerPhase::Down, DOWN, 1);
    mounted.frame(2);
    mounted.take();
    mounted.event(Mouse, PointerPhase::Move, MOVE, 110);
    assert_eq!(mounted.take(), [edge(DOWN, false), edge(MOVE, true)]);
    mounted.event(Mouse, PointerPhase::Move, END, 120);
    assert_eq!(mounted.take(), [edge(END, true)]);
    mounted.event(Mouse, PointerPhase::Up, END, 130);
    assert!(mounted.take().is_empty());
}

#[test]
fn mouse_click_collapses_the_custom_selection() {
    use PointerDeviceKind::Mouse;
    let mut mounted = Mounted::new();
    mounted.event(Mouse, PointerPhase::Down, DOWN, 1);
    mounted.event(Mouse, PointerPhase::Up, DOWN, 20);
    mounted.frame(30);
    assert_eq!(mounted.take(), [edge(DOWN, false), edge(DOWN, true)]);
    assert_eq!(
        mounted.controller.selection().status,
        SelectionStatus::Collapsed
    );
    assert_eq!(
        mounted.controller.selection().range,
        Some(SelectedContentRange::new(3, 3))
    );
    assert!(mounted.focus.has_primary_focus());
}

#[test]
fn mouse_and_touch_double_click_each_select_one_word() {
    for kind in [PointerDeviceKind::Mouse, PointerDeviceKind::Touch] {
        let mut mounted = Mounted::new();
        mounted.event(kind, PointerPhase::Down, DOWN, 1);
        mounted.event(kind, PointerPhase::Up, DOWN, 25);
        mounted.frame(30);
        mounted.take();
        mounted.event(kind, PointerPhase::Down, DOWN, 61);
        mounted.frame(65);
        mounted.event(kind, PointerPhase::Up, DOWN, 80);
        assert_eq!(
            mounted.take(),
            [SelectionEvent::SelectWord { position: DOWN }],
            "{kind:?}"
        );
        assert_eq!(mounted.controller.selected_text(), "word");
    }
}

#[test]
fn an_unheld_touch_drag_does_not_send_selection_edges() {
    use PointerDeviceKind::Touch;
    let mut mounted = Mounted::new();
    mounted.event(Touch, PointerPhase::Down, DOWN, 1);
    mounted.event(Touch, PointerPhase::Move, MOVE, 23);
    mounted.event(Touch, PointerPhase::Up, MOVE, 30);
    assert!(
        mounted
            .take()
            .into_iter()
            .all(|event| event == SelectionEvent::Clear)
    );
}

#[test]
fn touch_hold_selects_a_word_then_moves_the_end_with_word_granularity() {
    use PointerDeviceKind::Touch;
    let mut mounted = Mounted::new();
    mounted.event(Touch, PointerPhase::Down, DOWN, 1);
    mounted.frame(502);
    assert_eq!(
        mounted.take(),
        [SelectionEvent::SelectWord { position: DOWN }]
    );
    mounted.event(Touch, PointerPhase::Move, MOVE, 510);
    mounted.event(Touch, PointerPhase::Up, MOVE, 520);
    assert_eq!(
        mounted.take(),
        [SelectionEvent::WordEdgeUpdate {
            position: MOVE,
            is_end: true
        }]
    );
}

#[test]
fn cancelling_an_accepted_touch_hold_does_not_clear_selection() {
    use PointerDeviceKind::Touch;
    let mut mounted = Mounted::new();
    mounted.event(Touch, PointerPhase::Down, DOWN, 1);
    mounted.frame(502);
    mounted.event(Touch, PointerPhase::Cancel, DOWN, 508);
    assert_eq!(
        mounted.take(),
        [SelectionEvent::SelectWord { position: DOWN }]
    );
    assert_eq!(mounted.controller.selected_text(), "word");
}

#[test]
fn holding_a_mouse_does_not_select_a_word() {
    use PointerDeviceKind::Mouse;
    let mut mounted = Mounted::new();
    mounted.event(Mouse, PointerPhase::Down, DOWN, 1);
    mounted.frame(502);
    mounted.event(Mouse, PointerPhase::Up, DOWN, 510);
    assert_eq!(mounted.take(), [edge(DOWN, false), edge(DOWN, true)]);
}

#[test]
fn a_vertical_finger_drag_scrolls_the_parent_instead_of_selecting() {
    use PointerDeviceKind::Touch;
    use incular_widgets::{ScrollController, SingleChildScrollView};

    let controller = ScrollController::new();
    let mut mounted = Mounted::with_layout(1400., |surface| {
        SingleChildScrollView::new(surface)
            .controller(controller.clone())
            .into()
    });
    let start = Offset::new(200., 450.);
    mounted.event(Touch, PointerPhase::Down, start, 1);
    mounted.event(Touch, PointerPhase::Move, Offset::new(200., 340.), 25);
    mounted.event(Touch, PointerPhase::Move, Offset::new(200., 180.), 43);
    mounted.event(Touch, PointerPhase::Up, Offset::new(200., 180.), 49);
    mounted.frame(60);
    assert!(
        controller.offset() > 100.,
        "the real parent must consume the drag"
    );
    assert!(
        mounted
            .take()
            .into_iter()
            .all(|event| event == SelectionEvent::Clear)
    );
    assert!(!mounted.controller.selection().has_selection());
}

#[test]
fn a_shifted_surface_receives_global_positions_only_for_inside_presses() {
    use PointerDeviceKind::Mouse;
    use incular_widgets::Padding;

    let mut mounted = Mounted::with_layout(400., |surface| Padding::all(80., surface).into());
    let outside = Offset::new(12., 12.);
    mounted.event(Mouse, PointerPhase::Down, outside, 1);
    mounted.event(Mouse, PointerPhase::Up, outside, 25);
    assert!(mounted.take().is_empty());
    mounted.event(Mouse, PointerPhase::Down, DOWN, 480);
    mounted.event(Mouse, PointerPhase::Up, DOWN, 500);
    assert_eq!(mounted.take(), [edge(DOWN, false), edge(DOWN, true)]);
}

#[test]
fn a_touch_hold_publishes_both_boundary_links_and_paints_their_followers() {
    use incular_config::Alignment;
    use incular_core::Color;
    use incular_widgets::{Align, internal::Key};

    const HANDLE_COLOR: Color = Color::rgba(11, 23, 37, 255);
    let at = Instant::now();
    let spy = Rc::new(Spy::default());
    spy.endpoints.set([
        Some(SelectionPoint {
            local_position: Offset::new(0., 100.),
            line_height: 14.,
            handle_type: SelectionHandleType::Left,
        }),
        Some(SelectionPoint {
            local_position: Offset::new(160., 100.),
            line_height: 14.,
            handle_type: SelectionHandleType::Right,
        }),
    ]);
    let focus = FocusNode::new();
    let builder_positions = Rc::new(RefCell::new(Vec::new()));
    let controller = SelectionAreaController::new();
    let build = || {
        let positions = builder_positions.clone();
        SelectableSurface::new(SizedBox::new().width(160.).height(100.), spy.clone())
            .platform(TargetPlatform::Android)
            .focus_node(focus.clone())
            .with_controller(controller.clone())
            .selection_handle_builder(move |_, handle| {
                positions.borrow_mut().push(handle.anchor);
                Widget::box_(Size::new(22., 22.), HANDLE_COLOR).with_key(match handle.handle_type {
                    SelectionHandleType::Left => "start art",
                    SelectionHandleType::Right => "end art",
                    SelectionHandleType::Collapsed => "caret art",
                })
            })
    };
    let runtime = Runtime::new(Align::new(Alignment::CENTER, build()).into()).unwrap();
    let mut mounted = Mounted {
        runtime,
        at,
        spy: spy.clone(),
        focus: focus.clone(),
        controller: controller.clone(),
    };
    mounted.frame(0);
    let touch_at = Offset::new(380., 285.);
    mounted.event(PointerDeviceKind::Touch, PointerPhase::Down, touch_at, 1);
    mounted.frame(502);
    assert!(
        spy.links
            .borrow()
            .iter()
            .all(|link| link.as_ref().is_some_and(LayerLink::is_linked))
    );
    assert!(
        mounted
            .runtime
            .tree()
            .element_with_key(&Key::from("start art"))
            .is_none()
    );
    assert!(
        mounted
            .runtime
            .tree()
            .element_with_key(&Key::from("end art"))
            .is_none()
    );
    mounted.event(PointerDeviceKind::Touch, PointerPhase::Up, touch_at, 503);
    let (paint, _) = mounted
        .runtime
        .run_frame_at(Constraints::tight(SIZE), at + Duration::from_millis(504))
        .unwrap();
    let links = spy.links.borrow();
    let tree = mounted.runtime.tree();
    for (link, key, anchor, position) in [
        (
            &links[0],
            "start art",
            Offset::new(320., 350.),
            Offset::new(298., 350.),
        ),
        (
            &links[1],
            "end art",
            Offset::new(480., 350.),
            Offset::new(480., 350.),
        ),
    ] {
        let link = link.as_ref().unwrap();
        assert!(link.is_linked());
        assert_eq!(
            link.leader_transform()
                .unwrap()
                .transform_point(Offset::ZERO),
            anchor
        );
        let marker = tree.element_with_key(&Key::from(key)).unwrap();
        assert_eq!(tree.element_bounds(marker).unwrap().origin, position);
    }
    assert_eq!(paint.commands().iter().filter(|command| {
        matches!(command, incular_rendering::PaintCommand::Rect { color, .. } if *color == HANDLE_COLOR)
    }).count(), 2);
    let positions = builder_positions.borrow();
    assert!(positions.contains(&Offset::new(320., 350.)));
    assert!(positions.contains(&Offset::new(480., 350.)));
    drop(positions);
    let retained_links = links.clone();
    drop(links);
    let root = mounted.runtime.tree().root().unwrap();
    mounted
        .runtime
        .schedule_update(root, Align::new(Alignment::new(0.25, 0.2), build()).into())
        .unwrap();
    mounted.frame(600);
    assert_eq!(*spy.links.borrow(), retained_links);
    let tree = mounted.runtime.tree();
    for (name, position) in [
        ("start art", Offset::new(378., 400.)),
        ("end art", Offset::new(560., 400.)),
    ] {
        let marker = tree.element_with_key(&Key::from(name)).unwrap();
        assert_eq!(tree.element_bounds(marker).unwrap().origin, position);
    }

    let shifted_touch = Offset::new(480., 340.);
    mounted.event(
        PointerDeviceKind::Mouse,
        PointerPhase::Down,
        shifted_touch,
        800,
    );
    mounted.event(
        PointerDeviceKind::Mouse,
        PointerPhase::Up,
        shifted_touch,
        801,
    );
    mounted.frame(802);
    assert!(spy.links.borrow().iter().all(Option::is_none));
    assert!(
        retained_links
            .iter()
            .flatten()
            .all(|link| !link.is_linked())
    );
    assert!(
        mounted
            .runtime
            .tree()
            .element_with_key(&Key::from("start art"))
            .is_none()
    );
    assert!(
        mounted
            .runtime
            .tree()
            .element_with_key(&Key::from("end art"))
            .is_none()
    );

    mounted.event(
        PointerDeviceKind::Touch,
        PointerPhase::Down,
        shifted_touch,
        1300,
    );
    mounted.frame(1802);
    mounted.event(
        PointerDeviceKind::Touch,
        PointerPhase::Up,
        shifted_touch,
        1803,
    );
    mounted.frame(1804);
    let old_links = spy.links.borrow().clone();
    assert!(old_links.iter().flatten().all(LayerLink::is_linked));
    mounted
        .runtime
        .schedule_update(
            root,
            Align::new(Alignment::CENTER, SizedBox::shrink()).into(),
        )
        .unwrap();
    mounted.frame(1810);
    assert!(spy.links.borrow().iter().all(Option::is_none));
    assert!(old_links.iter().flatten().all(|link| !link.is_linked()));
}

#[test]
fn expanded_grips_pan_their_original_endpoint_even_when_they_cross() {
    use incular_core::Color;
    use incular_widgets::{
        Center, GestureDetector, HitTestBehavior, SelectableRegionSelectionStatus, Stack,
    };

    let mut mounted = Mounted::with_layout(100., |surface| {
        // The Flutter fixture has a route-barrier tap below the handles.
        Stack::new([
            Widget::from(
                GestureDetector::new(SizedBox::new().width(800.).height(600.))
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap(|| {}),
            )
            .with_key("handle background tap"),
            Center::new(SizedBox::new().width(160.).height(100.).child(
                surface.selection_handle_builder(|_, _| {
                    Widget::box_(Size::new(22., 22.), Color::rgba(11, 23, 37, 255))
                }),
            ))
            .into(),
        ])
        .into()
    });
    mounted.spy.keep_handle_geometry.set(true);
    mounted.spy.endpoints.set([
        Some(SelectionPoint {
            local_position: Offset::new(0., 100.),
            line_height: 14.,
            handle_type: SelectionHandleType::Left,
        }),
        Some(SelectionPoint {
            local_position: Offset::new(160., 100.),
            line_height: 14.,
            handle_type: SelectionHandleType::Right,
        }),
    ]);

    let touch = Offset::new(380., 285.);
    use PointerDeviceKind::Touch;
    mounted.event(Touch, PointerPhase::Down, touch, 1);
    mounted.frame(502);
    mounted.event(Touch, PointerPhase::Up, touch, 503);
    mounted.frame(720);
    assert_eq!(
        mounted.take(),
        [SelectionEvent::SelectWord { position: touch }]
    );
    let links = mounted.spy.links.borrow().clone();
    let status = mounted.controller.selection_status_notifier();
    assert_eq!(status.value(), SelectableRegionSelectionStatus::Finalized);
    let tree = mounted.runtime.tree();
    let miss_art = Offset::new(287., 364.);
    let barrier = tree
        .element_with_key(&"handle background tap".into())
        .unwrap();
    assert_eq!(
        tree.pointer_hit_test(miss_art).target(),
        tree.render_id(barrier)
    );

    for (i, (grip, first, first_expected, cross, crossed_expected, terminal)) in [
        (
            Offset::new(287., 364.),
            Offset::new(315., 366.),
            edge(Offset::new(321., 345.), false),
            Offset::new(489., 376.),
            edge(Offset::new(495., 355.), false),
            PointerPhase::Up,
        ),
        (
            Offset::new(492., 364.),
            Offset::new(491., 362.),
            edge(Offset::new(479., 341.), true),
            Offset::new(317., 352.),
            edge(Offset::new(305., 331.), true),
            PointerPhase::Cancel,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let millis = 1000 + 400 * i as u64;
        mounted.event(Touch, PointerPhase::Down, grip, millis);
        mounted.frame(millis + 8);
        assert!(mounted.take().is_empty(), "press must not dispatch an edge");
        assert_eq!(status.value(), SelectableRegionSelectionStatus::Finalized);
        if i == 0 {
            mounted.event(
                Touch,
                PointerPhase::Move,
                grip + Offset::new(1., 2.),
                millis + 10,
            );
            assert!(
                mounted.take().is_empty(),
                "barrier tap is still in the arena"
            );
            mounted.event(
                Touch,
                PointerPhase::Move,
                grip + Offset::new(27., 0.),
                millis + 12,
            );
            mounted.frame(millis + 14);
            assert!(
                mounted.take().is_empty(),
                "winning with Start does not dispatch the pre-win motion"
            );
        }
        mounted.event(Touch, PointerPhase::Move, first, millis + 16);
        assert_eq!(mounted.take(), [first_expected], "sub-slop sample");
        assert_eq!(status.value(), SelectableRegionSelectionStatus::Changing);
        mounted.frame(millis + 24);
        mounted.event(Touch, PointerPhase::Move, cross, millis + 32);
        assert_eq!(mounted.take(), [crossed_expected], "logical handle {i}");
        assert_eq!(status.value(), SelectableRegionSelectionStatus::Changing);
        mounted.event(Touch, terminal, cross, millis + 48);
        mounted.frame(millis + 64);
        assert!(mounted.take().is_empty(), "release/cancel is not an edge");
        assert_eq!(status.value(), SelectableRegionSelectionStatus::Finalized);
        assert_eq!(*mounted.spy.links.borrow(), links);
        assert_eq!(mounted.controller.selected_text(), "word");
    }
}

#[test]
fn a_scaled_custom_handle_adds_follower_local_delta_to_its_global_tip() {
    use incular_config::Alignment;
    use incular_core::Color;
    use incular_widgets::{Center, Transform};

    let mut m = Mounted::with_layout(100., |surface| {
        Center::new(
            SizedBox::new().width(160.).height(100.).child(
                Transform::scale(
                    2.,
                    surface.selection_handle_builder(|_, _| {
                        Widget::box_(Size::new(22., 22.), Color::rgba(11, 23, 37, 255))
                    }),
                )
                .alignment(Alignment::TOP_LEFT),
            ),
        )
        .into()
    });
    m.spy.keep_handle_geometry.set(true);
    m.spy.endpoints.set([
        Some(SelectionPoint {
            local_position: Offset::new(0., 100.),
            line_height: 14.,
            handle_type: SelectionHandleType::Left,
        }),
        Some(SelectionPoint {
            local_position: Offset::new(160., 100.),
            line_height: 14.,
            handle_type: SelectionHandleType::Right,
        }),
    ]);
    let inside = Offset::new(380., 300.);
    use PointerDeviceKind::Touch;
    m.event(Touch, PointerPhase::Down, inside, 1);
    m.frame(502);
    m.event(Touch, PointerPhase::Up, inside, 503);
    m.frame(504);
    assert_eq!(m.take(), [SelectionEvent::SelectWord { position: inside }]);
    assert_eq!(
        m.spy.links.borrow()[0]
            .as_ref()
            .unwrap()
            .leader_transform()
            .unwrap()
            .transform_point(Offset::ZERO),
        Offset::new(320., 450.),
    );
    m.event(Touch, PointerPhase::Down, Offset::new(292., 460.), 1000);
    m.frame(1008);
    assert!(m.take().is_empty());
    m.event(Touch, PointerPhase::Move, Offset::new(300., 464.), 1016);
    assert_eq!(m.take(), [edge(Offset::new(324., 445.), false)]);
    m.event(Touch, PointerPhase::Up, Offset::new(300., 464.), 1032);
    assert!(m.take().is_empty());
}

#[test]
fn a_pending_custom_handle_edge_retries_the_latest_sample_only_while_held() {
    use PointerDeviceKind::Touch;
    use incular_core::Color;
    use incular_widgets::Center;

    let mut m = Mounted::with_layout(100., |surface| {
        Center::new(SizedBox::new().width(160.).height(100.).child(
            surface.selection_handle_builder(|_, _| {
                Widget::box_(Size::new(22., 22.), Color::rgba(11, 23, 37, 255))
            }),
        ))
        .into()
    });
    m.spy.keep_handle_geometry.set(true);
    m.spy.endpoints.set([
        Some(SelectionPoint {
            local_position: Offset::new(0., 100.),
            line_height: 14.,
            handle_type: SelectionHandleType::Left,
        }),
        Some(SelectionPoint {
            local_position: Offset::new(160., 100.),
            line_height: 14.,
            handle_type: SelectionHandleType::Right,
        }),
    ]);
    let inside = Offset::new(380., 285.);
    m.event(Touch, PointerPhase::Down, inside, 1);
    m.frame(502);
    m.event(Touch, PointerPhase::Up, inside, 503);
    m.frame(504);
    m.take();
    m.event(Touch, PointerPhase::Down, Offset::new(306., 360.), 1000);
    m.frame(1008);
    m.spy.pending_edges.set(2);

    m.event(Touch, PointerPhase::Move, Offset::new(314., 364.), 1016);
    assert_eq!(m.take(), [edge(Offset::new(328., 347.), false)]);
    m.event(Touch, PointerPhase::Move, Offset::new(316., 370.), 1018);
    assert!(m.take().is_empty());
    m.frame(1024);
    assert_eq!(m.take(), [edge(Offset::new(330., 353.), false)]);
    m.frame(1040);
    assert_eq!(m.take(), [edge(Offset::new(330., 353.), false)]);
    m.frame(1056);
    assert!(m.take().is_empty());

    m.spy.pending_edges.set(2);
    let last = Offset::new(323., 373.);
    m.event(Touch, PointerPhase::Move, last, 1064);
    assert_eq!(m.take(), [edge(Offset::new(337., 356.), false)]);
    m.event(Touch, PointerPhase::Up, last, 1072);
    m.frame(1080);
    assert!(m.take().is_empty());
    assert_eq!(m.spy.pending_edges.get(), 1);
}

#[test]
fn a_continuous_mouse_edge_retries_but_a_held_word_edge_does_not() {
    use PointerDeviceKind::{Mouse, Touch};

    let mut m = Mounted::new();
    let down = Offset::new(340., 300.);
    let first = Offset::new(370., 290.);
    let newest = Offset::new(390., 280.);
    m.spy.pending_end_edges_only.set(true);
    m.spy.pending_edges.set(2);
    m.event(Mouse, PointerPhase::Down, down, 1);
    m.event(Mouse, PointerPhase::Move, first, 16);
    assert_eq!(m.take(), [edge(down, false), edge(first, true)]);
    m.event(Mouse, PointerPhase::Move, newest, 20);
    assert!(
        m.take().is_empty(),
        "coalesce the movement until after layout"
    );
    m.frame(24);
    assert_eq!(m.take(), [edge(newest, true)]);
    m.event(Mouse, PointerPhase::Up, newest, 32);
    m.frame(40);
    assert!(m.take().is_empty(), "release ends the scheduled edge");

    m.spy.pending_edges.set(2);
    m.event(Touch, PointerPhase::Down, down, 1000);
    m.frame(1501);
    assert_eq!(m.take(), [SelectionEvent::SelectWord { position: down }]);
    m.event(Touch, PointerPhase::Move, first, 1516);
    m.event(Touch, PointerPhase::Move, newest, 1520);
    assert_eq!(
        m.take(),
        [
            SelectionEvent::WordEdgeUpdate {
                position: first,
                is_end: true
            },
            SelectionEvent::WordEdgeUpdate {
                position: newest,
                is_end: true
            },
        ]
    );
    m.frame(1524);
    assert!(m.take().is_empty());
    m.event(Touch, PointerPhase::Up, newest, 1532);
}

#[test]
fn custom_selection_feedback_tracks_handle_geometry_on_android_but_not_ios() {
    use PointerDeviceKind::Touch;
    use incular_core::Color;
    use incular_platform::HapticFeedbackType::SelectionClick;
    use incular_widgets::Center;

    for platform in [TargetPlatform::Android, TargetPlatform::Ios] {
        let mut m = Mounted::with_layout(100., |surface| {
            Center::new(SizedBox::new().width(160.).height(100.).child(
                surface.platform(platform).selection_handle_builder(|_, _| {
                    Widget::box_(Size::new(22., 22.), Color::rgba(11, 23, 37, 255))
                }),
            ))
            .into()
        });
        m.runtime.set_text_target_platform(platform);
        let effects = Rc::new(RefCell::new(Vec::new()));
        let record = effects.clone();
        m.runtime
            .set_haptic_feedback_handler(Some(Rc::new(move |effect| {
                record.borrow_mut().push(effect);
            })));
        m.spy.keep_handle_geometry.set(true);
        m.spy.endpoints.set([
            Some(SelectionPoint {
                local_position: Offset::new(0., 100.),
                line_height: 14.,
                handle_type: SelectionHandleType::Left,
            }),
            Some(SelectionPoint {
                local_position: Offset::new(160., 100.),
                line_height: 14.,
                handle_type: SelectionHandleType::Right,
            }),
        ]);
        let word = Offset::new(380., 285.);
        m.event(Touch, PointerPhase::Down, word, 1);
        m.frame(502);
        m.event(Touch, PointerPhase::Up, word, 503);
        m.frame(720);
        assert_eq!(effects.take(), [SelectionClick], "{platform:?}");

        m.event(Touch, PointerPhase::Down, Offset::new(306., 360.), 1000);
        m.frame(1008);
        m.event(Touch, PointerPhase::Move, Offset::new(311., 362.), 1016);
        m.frame(1020);
        assert!(
            effects.borrow().is_empty(),
            "unchanged geometry: {platform:?}"
        );
        let changed = Offset::new(10., 100.);
        m.spy.next_start_point.set(Some(changed));
        m.event(Touch, PointerPhase::Move, Offset::new(314., 369.), 1024);
        m.frame(1028);
        assert_eq!(
            m.controller
                .selection_geometry()
                .start_selection_point
                .unwrap()
                .local_position,
            changed
        );
        let expected: &[_] = if platform == TargetPlatform::Android {
            &[SelectionClick]
        } else {
            &[]
        };
        assert_eq!(&*effects.borrow(), expected, "{platform:?}");
        m.event(Touch, PointerPhase::Move, Offset::new(317., 371.), 1032);
        m.event(Touch, PointerPhase::Up, Offset::new(317., 371.), 1036);
        m.frame(1040);
        assert_eq!(&*effects.borrow(), expected, "end of drag: {platform:?}");
    }
}

#[test]
fn active_sibling_focus_clears_the_custom_receiver_but_desktop_inactivity_parks_it() {
    use PointerDeviceKind::Touch;
    use incular_core::Color;
    use incular_runtime::ApplicationLifecycle;
    use incular_widgets::{Center, Focus, Positioned, Stack};

    let sibling_focus = FocusNode::new();
    let sibling = sibling_focus.clone();
    let mut m = Mounted::with_layout(100., |surface| {
        Stack::new([
            Widget::from(Center::new(
                SizedBox::new().width(160.).height(100.).child(
                    surface
                        .platform(TargetPlatform::Linux)
                        .selection_handle_builder(|_, _| {
                            Widget::box_(Size::new(22., 22.), Color::rgba(11, 23, 37, 255))
                                .with_key("custom focus artwork")
                        }),
                ),
            )),
            Positioned::builder()
                .left(0.)
                .top(0.)
                .child(Focus::new(SizedBox::square(20.)).node(sibling))
                .build()
                .into(),
        ])
        .into()
    });
    m.runtime.set_text_target_platform(TargetPlatform::Linux);
    m.runtime.transition_lifecycle(ApplicationLifecycle::Active);
    m.spy.keep_handle_geometry.set(true);
    m.spy.endpoints.set([
        Some(SelectionPoint {
            local_position: Offset::new(0., 100.),
            line_height: 14.,
            handle_type: SelectionHandleType::Left,
        }),
        Some(SelectionPoint {
            local_position: Offset::new(160., 100.),
            line_height: 14.,
            handle_type: SelectionHandleType::Right,
        }),
    ]);
    let seed = |m: &mut Mounted, at| {
        let contact = Offset::new(380., 285.);
        m.event(Touch, PointerPhase::Down, contact, at);
        m.frame(at + 501);
        m.event(Touch, PointerPhase::Up, contact, at + 502);
        m.frame(at + 504);
        assert!(m.focus.has_primary_focus());
        assert_eq!(m.controller.selected_text(), "word");
        assert_eq!(m.spy.selected_content().unwrap().plain_text, "word");
        assert!(
            m.spy
                .links
                .borrow()
                .iter()
                .flatten()
                .all(LayerLink::is_linked)
        );
        m.take();
    };
    seed(&mut m, 1);
    let grip = Offset::new(306., 360.);
    let at_edge = Offset::new(314., 364.);
    m.event(Touch, PointerPhase::Down, grip, 1000);
    m.frame(1008);
    m.spy.pending_edges.set(1);
    m.event(Touch, PointerPhase::Move, at_edge, 1016);
    assert_eq!(m.take(), [edge(Offset::new(328., 347.), false)]);
    assert_eq!(m.spy.pending_edges.get(), 0);
    sibling_focus.request_focus();
    m.frame(1020);
    assert!(sibling_focus.has_primary_focus());
    assert!(!m.focus.has_focus());
    assert_eq!(m.take(), [SelectionEvent::Clear]);
    assert_eq!(m.controller.selected_text(), "");
    assert!(m.spy.selected_content().is_none());
    assert!(m.spy.links.borrow().iter().all(Option::is_none));
    assert!(
        m.runtime
            .tree()
            .element_with_key(&"custom focus artwork".into())
            .is_none()
    );

    seed(&mut m, 1000);
    assert!(
        m.runtime
            .transition_lifecycle(ApplicationLifecycle::Inactive)
    );
    m.frame(1520);
    assert!(
        !m.focus.has_focus(),
        "the lifecycle test must actually park focus"
    );
    assert_eq!(m.controller.selected_text(), "word");
    assert_eq!(m.spy.selected_content().unwrap().plain_text, "word");
    assert!(m.take().is_empty());

    assert!(m.runtime.transition_lifecycle(ApplicationLifecycle::Active));
    m.frame(2540);
    assert!(m.focus.has_primary_focus());
    assert_eq!(m.controller.selected_text(), "word");
    assert!(m.take().is_empty());
}

#[test]
fn the_second_touch_handle_waits_on_ios_and_moves_concurrently_on_android() {
    use PointerDeviceKind::Touch;
    use incular_core::Color;
    use incular_widgets::Center;

    for platform in [TargetPlatform::Android, TargetPlatform::Ios] {
        let mut m = Mounted::with_layout(100., |surface| {
            Center::new(SizedBox::new().width(160.).height(100.).child(
                surface.platform(platform).selection_handle_builder(|_, _| {
                    Widget::box_(Size::new(22., 22.), Color::rgba(11, 23, 37, 255))
                }),
            ))
            .into()
        });
        m.runtime.set_text_target_platform(platform);
        m.spy.keep_handle_geometry.set(true);
        m.spy.endpoints.set([
            Some(SelectionPoint {
                local_position: Offset::new(0., 100.),
                line_height: 14.,
                handle_type: SelectionHandleType::Left,
            }),
            Some(SelectionPoint {
                local_position: Offset::new(160., 100.),
                line_height: 14.,
                handle_type: SelectionHandleType::Right,
            }),
        ]);
        let word = Offset::new(380., 285.);
        m.event(Touch, PointerPhase::Down, word, 1);
        m.frame(502);
        m.event(Touch, PointerPhase::Up, word, 503);
        m.frame(720);
        m.take();

        let start = Offset::new(306., 360.);
        m.contact(11, Touch, PointerPhase::Down, start, 1000);
        m.frame(1008);
        let start = start + Offset::new(10., 2.);
        m.contact(11, Touch, PointerPhase::Move, start, 1016);
        assert_eq!(
            m.take(),
            [edge(Offset::new(330., 345.), false)],
            "{platform:?}"
        );

        let end = Offset::new(491., 360.);
        m.contact(12, Touch, PointerPhase::Down, end, 1020);
        m.frame(1024);
        m.spy.pending_edges.set(1);
        let end = end + Offset::new(-7., 4.);
        m.contact(12, Touch, PointerPhase::Move, end, 1032);
        let parallel = platform == TargetPlatform::Android;
        let first_end = if parallel {
            vec![edge(Offset::new(473., 347.), true)]
        } else {
            vec![]
        };
        assert_eq!(m.take(), first_end, "{platform:?}");

        m.contact(11, Touch, PointerPhase::Up, start, 1036);
        m.frame(1040);
        assert!(m.take().is_empty(), "the other grip's old retry must stop");
        m.spy.pending_edges.set(0);
        let end = end + Offset::new(-11., -3.);
        m.contact(12, Touch, PointerPhase::Move, end, 1048);
        let resumed = if parallel {
            Offset::new(462., 344.)
        } else {
            Offset::new(469., 340.)
        };
        assert_eq!(m.take(), [edge(resumed, true)], "{platform:?}");
        m.contact(12, Touch, PointerPhase::Up, end, 1056);
        m.frame(1064);
        assert!(m.take().is_empty());
        assert_eq!(m.controller.selected_text(), "word");
    }
}

#[test]
fn stylus_updates_rebase_to_the_live_selection_endpoint() {
    use PointerDeviceKind::{Stylus, Touch};
    use incular_core::Color;
    use incular_widgets::Center;

    let mut m = Mounted::with_layout(100., |surface| {
        Center::new(SizedBox::new().width(160.).height(100.).child(
            surface.selection_handle_builder(|_, _| {
                Widget::box_(Size::new(22., 22.), Color::rgba(11, 23, 37, 255))
            }),
        ))
        .into()
    });
    m.spy.keep_handle_geometry.set(true);
    m.spy.endpoints.set([
        Some(SelectionPoint {
            local_position: Offset::new(0., 100.),
            line_height: 14.,
            handle_type: SelectionHandleType::Left,
        }),
        Some(SelectionPoint {
            local_position: Offset::new(160., 100.),
            line_height: 14.,
            handle_type: SelectionHandleType::Right,
        }),
    ]);
    let word = Offset::new(380., 285.);
    m.event(Touch, PointerPhase::Down, word, 1);
    m.frame(502);
    m.event(Touch, PointerPhase::Up, word, 503);
    m.frame(720);
    m.take();

    m.event(Stylus, PointerPhase::Down, Offset::new(306., 360.), 1000);
    m.frame(1008);
    m.event(Stylus, PointerPhase::Move, Offset::new(314., 362.), 1016);
    m.event(Stylus, PointerPhase::Move, Offset::new(325., 365.), 1024);
    assert_eq!(
        m.take(),
        [
            edge(Offset::new(328., 345.), false),
            edge(Offset::new(331., 346.), false),
        ]
    );
    m.event(Stylus, PointerPhase::Up, Offset::new(325., 365.), 1032);
    assert!(m.take().is_empty());
    assert_eq!(m.controller.selected_text(), "word");
}

#[test]
fn a_custom_handle_lens_tracks_the_latest_caret_and_leaves_on_cancel() {
    use PointerDeviceKind::Touch;
    use incular_core::{Color, Rect};
    use incular_widgets::{Center, MagnifierInfo, Positioned, TextMagnifierConfiguration};

    const LENS: &str = "custom handle lens";
    let infos = Rc::new(RefCell::new(Vec::<MagnifierInfo>::new()));
    let captured = infos.clone();
    let mut m = Mounted::with_layout(100., |surface| {
        let lens = TextMagnifierConfiguration::new(move |info| {
            captured.borrow_mut().push(info);
            let at = info.global_gesture_position - Offset::new(0., 25.);
            Some(
                Positioned::builder()
                    .left(at.x)
                    .top(at.y)
                    .width(14.)
                    .height(12.)
                    .child(
                        Widget::box_(Size::new(14., 12.), Color::rgba(210, 30, 90, 255))
                            .with_key(LENS),
                    )
                    .build()
                    .into(),
            )
        })
        .should_display_handles_in_magnifier(false);
        Center::new(
            SizedBox::new().width(160.).height(100.).child(
                surface
                    .magnifier_configuration(lens)
                    .selection_handle_builder(|_, _| {
                        Widget::box_(Size::new(22., 22.), Color::rgba(11, 23, 37, 255))
                    }),
            ),
        )
        .into()
    });
    m.spy.keep_handle_geometry.set(true);
    m.spy.endpoints.set([
        Some(SelectionPoint {
            local_position: Offset::new(0., 100.),
            line_height: 14.,
            handle_type: SelectionHandleType::Left,
        }),
        Some(SelectionPoint {
            local_position: Offset::new(160., 100.),
            line_height: 14.,
            handle_type: SelectionHandleType::Right,
        }),
    ]);
    let word = Offset::new(380., 285.);
    m.event(Touch, PointerPhase::Down, word, 1);
    m.frame(502);
    m.event(Touch, PointerPhase::Up, word, 503);
    m.frame(720);
    assert!(infos.borrow().is_empty());
    assert!(m.runtime.tree().element_with_key(&LENS.into()).is_none());

    let frame_info = |gesture, local_x| {
        let field = Rect::from_origin_size(Offset::new(320., 250.), Size::new(160., 100.));
        MagnifierInfo {
            global_gesture_position: gesture,
            current_line_boundaries: field,
            caret_rect: Rect::from_origin_size(Offset::new(local_x, 336.), Size::new(0., 14.)),
            field_bounds: field,
        }
    };
    let down = Offset::new(306., 360.);
    m.event(Touch, PointerPhase::Down, down, 1000);
    m.frame(1008);
    assert_eq!(infos.borrow().last(), Some(&frame_info(down, 320.)));
    let marker = m.runtime.tree().element_with_key(&LENS.into()).unwrap();
    assert_eq!(
        m.runtime.tree().element_bounds(marker).unwrap().origin,
        Offset::new(306., 335.)
    );

    m.spy.next_start_point.set(Some(Offset::new(12., 100.)));
    let moved = Offset::new(314., 364.);
    m.event(Touch, PointerPhase::Move, moved, 1016);
    m.frame(1024);
    assert_eq!(infos.borrow().last(), Some(&frame_info(moved, 332.)));
    assert_eq!(
        m.runtime.tree().element_with_key(&LENS.into()),
        Some(marker)
    );
    assert_eq!(
        m.runtime.tree().element_bounds(marker).unwrap().origin,
        Offset::new(314., 339.)
    );
    m.event(Touch, PointerPhase::Cancel, moved, 1032);
    m.frame(1040);
    assert!(m.runtime.tree().element_with_key(&LENS.into()).is_none());
    assert_eq!(m.controller.selected_text(), "word");
}

#[test]
fn custom_secondary_click_focuses_and_uses_the_platform_selection_route() {
    use incular_widgets::Center;

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let mut m = Mounted::with_layout(100., |surface| {
            Center::new(
                SizedBox::new()
                    .width(160.)
                    .height(100.)
                    .child(surface.platform(platform)),
            )
            .into()
        });
        m.runtime.set_text_target_platform(platform);
        m.spy
            .selection_rect_override
            .set(Some(Rect::from_origin_size(
                Offset::new(25., 10.),
                Size::new(35., 30.),
            )));
        let outside = Offset::new(432., 288.);
        m.secondary_click(outside, 1);
        assert!(m.focus.has_primary_focus(), "{platform:?}");
        let selects_word = matches!(platform, TargetPlatform::Ios | TargetPlatform::MacOs);
        let expected = if selects_word {
            vec![SelectionEvent::SelectWord { position: outside }]
        } else {
            vec![edge(outside, false), edge(outside, true)]
        };
        assert_eq!(m.take(), expected, "{platform:?}");

        let word = Offset::new(354., 280.);
        m.event(PointerDeviceKind::Touch, PointerPhase::Down, word, 1000);
        m.frame(1501);
        m.event(PointerDeviceKind::Touch, PointerPhase::Up, word, 1502);
        m.frame(1510);
        assert_eq!(m.controller.selected_text(), "word");
        m.take();
        let inside = Offset::new(355., 281.);
        m.secondary_click(inside, 2000);
        let expected = if selects_word {
            vec![SelectionEvent::SelectWord { position: inside }]
        } else {
            Vec::new()
        };
        assert_eq!(m.take(), expected, "{platform:?}");
        assert_eq!(m.controller.selected_text(), "word");
        // Right and bottom edges are excluded from Flutter Rect.contains.
        let edge_point = Offset::new(380., 281.);
        m.secondary_click(edge_point, 2400);
        let expected = if selects_word {
            vec![SelectionEvent::SelectWord {
                position: edge_point,
            }]
        } else {
            vec![edge(edge_point, false), edge(edge_point, true)]
        };
        assert_eq!(m.take(), expected, "{platform:?}");
        assert_eq!(
            m.controller.selected_text(),
            if selects_word { "word" } else { "" }
        );
    }
}

#[test]
fn custom_secondary_menu_uses_live_selection_and_platform_toggle_rules() {
    use incular_core::{Color, Rect};
    use incular_widgets::{Center, Clip, Positioned, Stack, TextSelectionToolbarAnchors};

    const MENU: &str = "custom secondary menu";
    const CHILD: &str = "custom painting";
    const HANDLE: &str = "secondary menu start handle";
    let first = Offset::new(354., 280.);
    let second = Offset::new(355., 281.);

    for platform in [TargetPlatform::Linux, TargetPlatform::MacOs] {
        let builds = Rc::new(RefCell::new(Vec::new()));
        let capture = builds.clone();
        let mut m = Mounted::with_layout(100., |surface| {
            Center::new(
                SizedBox::new().width(160.).height(100.).child(
                    Widget::from(
                        surface
                            .platform(platform)
                            .selection_handle_builder(|_, endpoint| {
                                let widget =
                                    Widget::box_(Size::new(22., 22.), Color::rgba(11, 23, 37, 255));
                                if endpoint.handle_type == SelectionHandleType::Left {
                                    widget.with_key(HANDLE)
                                } else {
                                    widget
                                }
                            })
                            .secondary_context_menu_builder(move |_, anchors, selection| {
                                capture
                                    .borrow_mut()
                                    .push((anchors, selection.selected_text()));
                                let at = anchors.primary_anchor + Offset::new(12., 14.);
                                Stack::new([Positioned::builder()
                                    .left(at.x)
                                    .top(at.y)
                                    .child(
                                        Widget::box_(
                                            Size::new(24., 16.),
                                            Color::rgba(210, 30, 90, 255),
                                        )
                                        .with_key(MENU),
                                    )
                                    .build()])
                                .clip_behavior(Clip::None)
                                .into()
                            }),
                    )
                    .with_key(CHILD),
                ),
            )
            .into()
        });
        m.runtime.set_text_target_platform(platform);
        m.spy
            .selection_rect_override
            .set(Some(Rect::from_origin_size(
                Offset::new(25., 10.),
                Size::new(35., 30.),
            )));
        m.spy.endpoints.set([
            Some(SelectionPoint {
                local_position: Offset::new(0., 100.),
                line_height: 14.,
                handle_type: SelectionHandleType::Left,
            }),
            Some(SelectionPoint {
                local_position: Offset::new(160., 100.),
                line_height: 14.,
                handle_type: SelectionHandleType::Right,
            }),
        ]);

        m.event(PointerDeviceKind::Touch, PointerPhase::Down, first, 1);
        m.frame(502);
        m.event(PointerDeviceKind::Touch, PointerPhase::Up, first, 503);
        m.frame(520);
        assert_eq!(m.controller.selected_text(), "word");
        m.take();
        assert!(builds.borrow().is_empty());

        let active = |m: &Mounted| m.runtime.tree().element_with_key(&MENU.into());
        let child = m.runtime.tree().element_with_key(&CHILD.into()).unwrap();
        let is_mac = platform == TargetPlatform::MacOs;
        m.secondary_click(first, 1000);
        let menu = active(&m).expect("the configured menu mounted");
        assert!(m.runtime.tree().element_with_key(&HANDLE.into()).is_some());
        assert_eq!(
            m.runtime.tree().element_bounds(menu).unwrap().origin,
            first + Offset::new(12., 14.)
        );
        assert_eq!(
            builds.borrow().last(),
            Some(&(TextSelectionToolbarAnchors::at(first), "word".to_string()))
        );
        assert!(m.focus.has_primary_focus());
        let events = if is_mac {
            vec![SelectionEvent::SelectWord { position: first }]
        } else {
            Vec::new()
        };
        assert_eq!(m.take(), events, "{platform:?}");

        m.secondary_click(if is_mac { first } else { second }, 1500);
        assert!(active(&m).is_none(), "{platform:?}");
        assert!(m.take().is_empty());
        assert_eq!(m.controller.selected_text(), "word");
        assert!(m.runtime.tree().element_with_key(&HANDLE.into()).is_none());
        m.secondary_click(second, 2000);
        assert_ne!(active(&m), Some(menu));
        assert!(m.runtime.tree().element_with_key(&HANDLE.into()).is_some());
        assert_eq!(
            builds.borrow().last(),
            Some(&(TextSelectionToolbarAnchors::at(second), "word".to_string()))
        );

        m.event(PointerDeviceKind::Mouse, PointerPhase::Down, first, 2500);
        m.frame(2510);
        m.event(PointerDeviceKind::Mouse, PointerPhase::Up, first, 2511);
        m.frame(2520);
        assert!(active(&m).is_none());
        assert!(m.focus.has_primary_focus());
        assert_eq!(
            m.runtime.tree().element_with_key(&CHILD.into()),
            Some(child)
        );
    }
}

#[test]
fn rotated_custom_surface_right_click_uses_painted_bounds_not_the_hit_map() {
    use incular_widgets::{Center, Transform};
    for transform_hit_tests in [true, false] {
        let mut m = Mounted::with_layout(100., |surface| {
            Center::new(
                Transform::rotation(
                    std::f32::consts::FRAC_PI_4,
                    SizedBox::new()
                        .width(160.)
                        .height(100.)
                        .child(surface.platform(TargetPlatform::Linux)),
                )
                .transform_hit_tests(transform_hit_tests),
            )
            .into()
        });
        m.runtime.set_text_target_platform(TargetPlatform::Linux);
        m.spy
            .selection_rect_override
            .set(Some(Rect::from_origin_size(
                Offset::new(25., 10.),
                Size::new(35., 30.),
            )));
        let word = Offset::new(391., 256.);
        m.event(PointerDeviceKind::Touch, PointerPhase::Down, word, 1);
        m.frame(502);
        m.event(PointerDeviceKind::Touch, PointerPhase::Up, word, 503);
        m.frame(520);
        assert_eq!(m.controller.selected_text(), "word");
        m.take();

        m.secondary_click(Offset::new(411., 270.), 1000);
        assert_eq!(m.take(), [], "transform_hit_tests={transform_hit_tests}");
        assert_eq!(m.controller.selected_text(), "word");
        let outside = Offset::new(430., 270.);
        m.secondary_click(outside, 1600);
        assert_eq!(m.take(), [edge(outside, false), edge(outside, true)]);
        assert!(m.controller.selected_text().is_empty());
        assert!(m.focus.has_primary_focus());
    }
}

#[test]
fn delayed_custom_secondary_press_checks_the_current_paint_transform() {
    use incular_core::SECONDARY_POINTER_BUTTON;
    use incular_widgets::{Center, GestureDetector, Transform};
    for early_release in [false, true] {
        let angle = Rc::new(Cell::new(0.));
        let revision = Rc::new(Cell::new(0));
        let current_angle = angle.clone();
        let mut m = Mounted::with_layout(100., |surface| {
            let surface = Widget::from(surface.platform(TargetPlatform::Linux));
            let child = Widget::stateful_builder(revision.clone(), move |_| {
                Center::new(Transform::rotation(
                    current_angle.get(),
                    SizedBox::new()
                        .width(160.)
                        .height(100.)
                        .child(surface.clone()),
                ))
                .into()
            });
            GestureDetector::new(child).on_secondary_tap(|| {}).into()
        });
        m.runtime.set_text_target_platform(TargetPlatform::Linux);
        m.spy
            .selection_rect_override
            .set(Some(Rect::from_origin_size(
                Offset::new(25., 10.),
                Size::new(35., 30.),
            )));
        let word = Offset::new(354., 280.);
        m.event(PointerDeviceKind::Touch, PointerPhase::Down, word, 1);
        m.frame(502);
        m.event(PointerDeviceKind::Touch, PointerPhase::Up, word, 503);
        m.frame(520);
        assert_eq!(m.controller.selected_text(), "word");
        m.take();
        let notifications = Rc::new(Cell::new(0));
        let count = notifications.clone();
        let _subscription = m
            .controller
            .selection_status_notifier()
            .add_listener(move || {
                count.set(count.get() + 1);
            });

        let press = |m: &mut Mounted, phase, millis| {
            m.runtime.handle_input_at(
                InputEvent::PointerWithMetadata {
                    pointer: 1,
                    device: 1,
                    kind: PointerDeviceKind::Mouse,
                    phase,
                    position: Offset::new(411., 270.),
                    buttons: if phase == PointerPhase::Down {
                        SECONDARY_POINTER_BUTTON
                    } else {
                        0
                    },
                    button: Some(SECONDARY_POINTER_BUTTON),
                    sample: Default::default(),
                },
                m.at + Duration::from_millis(millis),
            );
        };
        press(&mut m, PointerPhase::Down, 1000);
        m.frame(1030);
        assert!(
            m.take().is_empty(),
            "the outer tap delays secondary tap-down"
        );
        assert_eq!(notifications.get(), 0);
        angle.set(std::f32::consts::FRAC_PI_4);
        revision.set(1);
        m.frame(1060);
        if !early_release {
            m.frame(1120);
            assert!(
                m.take().is_empty(),
                "the timed tap-down is inside the new paint bounds"
            );
            assert_eq!(
                notifications.get(),
                2,
                "changing and finalized at the deadline"
            );
        } else {
            assert_eq!(notifications.get(), 0, "released before the deadline");
        }
        press(
            &mut m,
            PointerPhase::Up,
            if early_release { 1061 } else { 1121 },
        );
        m.frame(1130);
        assert!(m.take().is_empty());
        assert_eq!(m.controller.selected_text(), "word");
        assert_eq!(
            notifications.get(),
            2,
            "the tap-down was delivered exactly once"
        );
    }
}

#[test]
fn focused_custom_surface_copies_the_exact_payload_and_selects_all_by_key() {
    use incular_core::{Code, KeyboardEvent, KeyboardKey, Modifiers, NamedKey};
    use incular_platform::TransferReadRequest;
    use incular_widgets::{Center, Focus, Stack};
    const PAYLOAD: &str = "  café 💡\nsecond  ";

    for platform in [TargetPlatform::Linux, TargetPlatform::MacOs] {
        let sibling = FocusNode::new();
        let other = sibling.clone();
        let mut m = Mounted::with_layout(100., |surface| {
            let target = Widget::from(Center::new(
                SizedBox::new()
                    .width(160.)
                    .height(100.)
                    .child(surface.platform(platform)),
            ));
            Stack::new([
                target,
                Widget::from(Focus::new(SizedBox::shrink()).node(other)),
            ])
            .into()
        });
        m.runtime.set_text_target_platform(platform);
        m.spy.selected_payload.replace(Some(PAYLOAD.to_owned()));
        m.focus.request_focus();
        m.frame(16);
        assert!(m.focus.has_primary_focus());
        m.runtime.set_clipboard_text("previous");
        let modifier = if platform == TargetPlatform::MacOs {
            Modifiers::META
        } else {
            Modifiers::CONTROL
        };
        let key = |m: &mut Mounted, code, millis| {
            let mut event =
                KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Unidentified), code);
            event.modifiers = modifier;
            let mut up = event.clone();
            up.state = incular_core::KeyState::Up;
            m.runtime
                .handle_input_at(InputEvent::Key(event), m.at + Duration::from_millis(millis));
            m.runtime.handle_input_at(
                InputEvent::Key(up),
                m.at + Duration::from_millis(millis + 1),
            );
            m.frame(millis + 2);
        };
        let clipboard = |m: &mut Mounted| {
            m.runtime
                .read_clipboard(TransferReadRequest::all())
                .unwrap()
                .plain_text_value()
                .unwrap()
                .unwrap()
                .to_string()
        };
        key(&mut m, Code::KeyC, 40);
        assert_eq!(clipboard(&mut m), "previous");
        assert!(m.take().is_empty());
        key(&mut m, Code::KeyA, 80);
        assert_eq!(
            m.take(),
            [SelectionEvent::Clear, SelectionEvent::SelectAll],
            "{platform:?}"
        );
        assert_eq!(m.controller.selected_text(), PAYLOAD);
        assert!(m.focus.has_primary_focus());
        key(&mut m, Code::KeyC, 120);
        assert_eq!(clipboard(&mut m), PAYLOAD);
        assert!(m.take().is_empty());

        sibling.request_focus();
        m.frame(162);
        assert_eq!(m.take(), [SelectionEvent::Clear]);
        assert!(m.controller.selected_text().is_empty());
        m.runtime.set_clipboard_text("untouched");
        key(&mut m, Code::KeyC, 200);
        assert_eq!(clipboard(&mut m), "untouched");
        assert!(sibling.has_primary_focus());
    }
}

#[test]
fn keyboard_expansion_keeps_the_custom_edge_when_the_direction_reverses() {
    use incular_core::{Code, KeyState, KeyboardEvent, KeyboardKey, Modifiers, NamedKey};
    use incular_widgets::TextGranularity;

    let mut m = Mounted::with_layout(100., |surface| {
        surface.platform(TargetPlatform::Linux).into()
    });
    m.runtime.set_text_target_platform(TargetPlatform::Linux);
    m.spy.endpoints.set([
        Some(SelectionPoint {
            local_position: Offset::new(120., 70.),
            line_height: 14.,
            handle_type: SelectionHandleType::Right,
        }),
        Some(SelectionPoint {
            local_position: Offset::new(25., 20.),
            line_height: 14.,
            handle_type: SelectionHandleType::Left,
        }),
    ]);
    m.focus.request_focus();
    m.frame(12);
    let key = |m: &mut Mounted, code, modifiers, millis: u64| {
        let mut event = KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Unidentified), code);
        event.modifiers = modifiers;
        let mut up = event.clone();
        up.state = KeyState::Up;
        m.runtime
            .handle_input_at(InputEvent::Key(event), m.at + Duration::from_millis(millis));
        m.runtime.handle_input_at(
            InputEvent::Key(up),
            m.at + Duration::from_millis(millis + 1),
        );
        m.frame(millis + 2);
    };

    key(&mut m, Code::ArrowRight, Modifiers::SHIFT, 20);
    assert!(m.take().is_empty());
    key(&mut m, Code::KeyA, Modifiers::CONTROL, 40);
    assert_eq!(m.take(), [SelectionEvent::Clear, SelectionEvent::SelectAll]);
    key(&mut m, Code::ArrowRight, Modifiers::SHIFT, 60);
    key(&mut m, Code::ArrowLeft, Modifiers::SHIFT, 80);
    key(&mut m, Code::ArrowRight, Modifiers::empty(), 100);
    key(
        &mut m,
        Code::ArrowRight,
        Modifiers::SHIFT | Modifiers::CONTROL,
        120,
    );
    key(
        &mut m,
        Code::End,
        Modifiers::SHIFT | Modifiers::CONTROL,
        140,
    );
    let event = |forward, is_end, granularity| SelectionEvent::GranularlyExtend {
        forward,
        is_end,
        granularity,
    };
    assert_eq!(
        m.take(),
        [
            event(true, false, TextGranularity::Character),
            event(false, false, TextGranularity::Character),
            event(true, false, TextGranularity::Word),
            event(true, false, TextGranularity::Document),
        ]
    );
    assert!(m.focus.has_primary_focus());
    key(&mut m, Code::KeyA, Modifiers::CONTROL, 160);
    m.take();
    key(&mut m, Code::ArrowLeft, Modifiers::SHIFT, 180);
    assert_eq!(m.take(), [event(false, true, TextGranularity::Character)]);
}

#[test]
fn vertical_keyboard_expansion_rebases_the_custom_column_when_the_surface_moves() {
    use incular_core::{Code, KeyState, KeyboardEvent, KeyboardKey, Modifiers, NamedKey};
    use incular_widgets::{Center, SelectionExtendDirection, Transform};
    let shift = Rc::new(Cell::new(0.));
    let revision = Rc::new(Cell::new(0));
    let live_shift = shift.clone();
    let mut m = Mounted::with_layout(100., |surface| {
        let surface = Widget::from(surface.platform(TargetPlatform::Linux));
        Widget::stateful_builder(revision.clone(), move |_| {
            Center::new(Transform::translation(
                Offset::new(live_shift.get(), 0.),
                SizedBox::new()
                    .width(160.)
                    .height(100.)
                    .child(surface.clone()),
            ))
            .into()
        })
    });
    m.runtime.set_text_target_platform(TargetPlatform::Linux);
    m.spy.endpoints.set([
        Some(SelectionPoint {
            local_position: Offset::new(25., 20.),
            line_height: 14.,
            handle_type: SelectionHandleType::Left,
        }),
        Some(SelectionPoint {
            local_position: Offset::new(120., 70.),
            line_height: 14.,
            handle_type: SelectionHandleType::Right,
        }),
    ]);
    m.spy.next_vertical_end.set(Some(Offset::new(45., 85.)));
    m.focus.request_focus();
    m.frame(12);
    let key = |m: &mut Mounted, code, modifiers, millis: u64| {
        let mut event = KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Unidentified), code);
        event.modifiers = modifiers;
        let mut up = event.clone();
        up.state = KeyState::Up;
        m.runtime
            .handle_input_at(InputEvent::Key(event), m.at + Duration::from_millis(millis));
        m.runtime.handle_input_at(
            InputEvent::Key(up),
            m.at + Duration::from_millis(millis + 1),
        );
        m.frame(millis + 2);
    };
    let event = |dx, direction| SelectionEvent::DirectionallyExtend {
        dx,
        is_end: true,
        direction,
    };
    key(&mut m, Code::KeyA, Modifiers::CONTROL, 20);
    m.take();
    key(&mut m, Code::ArrowDown, Modifiers::SHIFT, 40);
    assert_eq!(m.take(), [event(440., SelectionExtendDirection::NextLine)]);
    assert_eq!(
        m.controller
            .selection_geometry()
            .end_selection_point
            .unwrap()
            .local_position
            .x,
        45.
    );
    shift.set(30.);
    revision.set(1);
    m.frame(60);
    key(&mut m, Code::ArrowDown, Modifiers::SHIFT, 80);
    key(&mut m, Code::ArrowUp, Modifiers::SHIFT, 100);
    assert_eq!(
        m.take(),
        [
            event(470., SelectionExtendDirection::NextLine),
            event(470., SelectionExtendDirection::PreviousLine),
        ]
    );
    key(&mut m, Code::ArrowLeft, Modifiers::SHIFT, 120);
    m.take();
    key(&mut m, Code::ArrowDown, Modifiers::SHIFT, 140);
    assert_eq!(m.take(), [event(395., SelectionExtendDirection::NextLine)]);
    assert!(m.focus.has_primary_focus());
}
