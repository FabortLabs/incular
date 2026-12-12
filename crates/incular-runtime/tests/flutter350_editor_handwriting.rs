//! Real editor pointer and handle routing with an observed handwriting host.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size,
    time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    EditableText, FocusNode, SizedBox, TextSelectionGestureDetectorBuilder, TextSelectionHandles,
    internal::TextEditingController,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Probe,
    Start,
}

struct Rig {
    runtime: Runtime,
    controller: TextEditingController,
    node: FocusNode,
    log: Rc<RefCell<Vec<Call>>>,
    now: Instant,
    pointer: u64,
}

impl Rig {
    fn new(available: bool, policy: TargetPlatform, enabled: bool) -> Self {
        let controller = TextEditingController::with_text("Lorem ipsum dolor sit amet");
        let node = FocusNode::new();
        let field = EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .size(Size::new(400., 32.))
            .focus_node(node.clone())
            .show_selection_handles(true)
            .selection_handles_builder(|_, _| SizedBox::shrink().into())
            .stylus_handwriting_enabled(enabled);
        let field = TextSelectionGestureDetectorBuilder::new().build_gesture_detector(field);
        let mut runtime = Runtime::new(field.into()).unwrap();
        runtime.set_text_target_platform(policy);
        let log = Rc::new(RefCell::new(Vec::new()));
        runtime.set_android_stylus_handwriting_handler(
            {
                let log = log.clone();
                move || {
                    log.borrow_mut().push(Call::Probe);
                    available
                }
            },
            {
                let log = log.clone();
                move || log.borrow_mut().push(Call::Start)
            },
        );
        let mut rig = Self {
            runtime,
            controller,
            node,
            log,
            now: Instant::now(),
            pointer: 0,
        };
        rig.frame(0);
        assert!(!rig.node.has_focus());
        rig
    }

    fn frame(&mut self, ms: u64) {
        self.now += Duration::from_millis(ms);
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(400., 120.)), self.now)
            .unwrap();
    }

    fn input(&mut self, phase: PointerPhase, kind: PointerDeviceKind, position: Offset) {
        self.now += Duration::from_millis(2);
        if phase == PointerPhase::Down {
            self.pointer += 1;
        }
        self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: self.pointer,
                device: 1,
                kind,
                buttons: if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: Default::default(),
                phase,
                position,
            },
            self.now,
        );
    }

    fn handles(&self) -> TextSelectionHandles {
        let field = self.runtime.focused_element().unwrap();
        self.runtime
            .tree()
            .text_field_selection_handles(field)
            .unwrap()
            .handles()
            .unwrap()
    }
}

#[test]
fn an_available_android_handwriting_host_is_asked_then_started_on_pen_down() {
    let mut rig = Rig::new(true, TargetPlatform::Android, true);
    let point = Offset::new(40., 10.);
    rig.input(PointerPhase::Down, PointerDeviceKind::Stylus, point);
    rig.frame(100);
    assert_eq!(*rig.log.borrow(), [Call::Probe, Call::Start]);
    rig.input(PointerPhase::Up, PointerDeviceKind::Stylus, point);
    rig.frame(0);
    assert!(rig.node.has_focus());
    assert_eq!(*rig.log.borrow(), [Call::Probe, Call::Start]);
}

#[test]
fn an_unavailable_android_handwriting_host_is_not_started() {
    let mut rig = Rig::new(false, TargetPlatform::Android, true);
    let point = Offset::new(40., 10.);
    rig.input(PointerPhase::Down, PointerDeviceKind::Stylus, point);
    rig.frame(100);
    assert_eq!(*rig.log.borrow(), [Call::Probe]);
    rig.input(PointerPhase::Up, PointerDeviceKind::Stylus, point);
    assert_eq!(*rig.log.borrow(), [Call::Probe]);
}

#[test]
fn a_mouse_or_an_ineligible_editor_never_asks_the_handwriting_host() {
    for (kind, platform, enabled) in [
        (PointerDeviceKind::Mouse, TargetPlatform::Android, true),
        (PointerDeviceKind::Stylus, TargetPlatform::Ios, true),
        (PointerDeviceKind::Stylus, TargetPlatform::Android, false),
    ] {
        let mut rig = Rig::new(true, platform, enabled);
        let point = Offset::new(40., 10.);
        rig.input(PointerPhase::Down, kind, point);
        rig.frame(100);
        rig.input(PointerPhase::Up, kind, point);
        assert!(rig.log.borrow().is_empty());
    }
}

fn check_handle_drag(range: bool) {
    let mut rig = Rig::new(true, TargetPlatform::Android, true);
    let point = Offset::new(20., 10.);
    rig.input(PointerPhase::Down, PointerDeviceKind::Touch, point);
    if range {
        rig.frame(600);
    }
    rig.input(PointerPhase::Up, PointerDeviceKind::Touch, point);
    rig.frame(0);
    let handles = rig.handles();
    let handle = if range {
        handles.end.unwrap()
    } else {
        handles.start
    };
    let rect = handle.rect();
    let center = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
    let before = rig.controller.selection();
    rig.input(PointerPhase::Down, PointerDeviceKind::Stylus, center);
    rig.frame(100);
    assert!(rig.log.borrow().is_empty());
    assert_eq!(rig.controller.selection(), before);

    let end = center + Offset::new(20., 0.);
    rig.input(PointerPhase::Move, PointerDeviceKind::Stylus, end);
    let after = rig.controller.selection();
    assert!(after.extent > before.extent);
    if range {
        assert_eq!(after.base, before.base);
    } else {
        assert_eq!(after.base, after.extent);
    }
    rig.input(PointerPhase::Up, PointerDeviceKind::Stylus, end);
    assert!(rig.log.borrow().is_empty());
}

#[test]
fn a_pen_drag_moves_the_collapsed_handle_without_handwriting() {
    check_handle_drag(false);
}

#[test]
fn a_pen_drag_extends_the_end_handle_without_handwriting() {
    check_handle_drag(true);
}
