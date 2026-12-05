//! Mounted custom selectable counterparts to widgets/selectable_region_test.dart.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{Constraints, TargetPlatform};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    FocusNode, Selectable, SelectableSurface, SelectedContent, SelectedContentRange,
    SelectionAreaController, SelectionDetails, SelectionEvent, SelectionGeometry, SelectionResult,
    SelectionStatus, SizedBox, Widget,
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
}

impl Selectable for Spy {
    fn dispatch_selection_event(&self, event: SelectionEvent) -> SelectionResult {
        self.events.borrow_mut().push(event);
        self.status.set(match event {
            SelectionEvent::Clear => SelectionStatus::None,
            SelectionEvent::CharacterEdgeUpdate { .. } => SelectionStatus::Collapsed,
            _ => SelectionStatus::Uncollapsed,
        });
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
                ..Default::default()
            },
        }
    }

    fn selected_content(&self) -> Option<SelectedContent> {
        match self.status.get() {
            SelectionStatus::None => None,
            SelectionStatus::Collapsed => Some(SelectedContent::new("")),
            SelectionStatus::Uncollapsed => Some(SelectedContent::new("word")),
        }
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
        self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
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
