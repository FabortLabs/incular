//! Mounted selection-region handles: Android and iOS hold/release order.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Alignment, Constraints, TargetPlatform, TextDirection};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size,
    time::Instant,
};
use incular_runtime::Runtime;
use incular_text::TextSelection;
use incular_widgets::{
    Align, Directionality, Positioned, SelectableRegion, SelectionHandleType, SizedBox, Text,
    TextSelectionHandlesState, Widget,
    internal::ElementId,
};

struct Scene {
    runtime: Runtime,
    label: ElementId,
    time: Instant,
    builds: Rc<RefCell<Vec<&'static str>>>,
}

impl Scene {
    fn new(platform: TargetPlatform) -> Self {
        let builds = Rc::new(RefCell::new(Vec::new()));
        let text = Widget::from(Text::new("How are you?")).with_key("text");
        let region = SelectableRegion::new(Align::new(Alignment::CENTER, text))
            .selection_handle_builder({
                let builds = Rc::clone(&builds);
                move |_, handle| {
                    builds.borrow_mut().push("handle");
                    let key = match handle.handle_type {
                        SelectionHandleType::Left => "start",
                        SelectionHandleType::Right => "end",
                        SelectionHandleType::Collapsed => "collapsed",
                    };
                    let rect = handle.rect();
                    Widget::from(Positioned::new(SizedBox::from_size(rect.size))
                        .left(rect.origin.x)
                        .top(rect.origin.y))
                    .with_key(key)
                }
            })
            .context_menu_builder({
                let builds = Rc::clone(&builds);
                move |_, _| {
                    builds.borrow_mut().push("contextMenu");
                    Widget::from(SizedBox::shrink()).with_key("toolbar")
                }
            });
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, region).into()).unwrap();
        runtime.set_text_target_platform(platform);
        let time = Instant::now();
        runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), time)
            .unwrap();
        let label = runtime.tree().element_with_key(&"text".into()).unwrap();
        Self { runtime, label, time, builds }
    }

    fn frame(&mut self, millis: u64) {
        self.time += Duration::from_millis(millis);
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), self.time)
            .unwrap();
    }

    fn pointer(&mut self, phase: PointerPhase, offset: usize) {
        let tree = self.runtime.tree();
        let (transform, size) = tree.element_geometry(self.label).unwrap();
        let layout = tree.text_layout(tree.render_id(self.label).unwrap()).unwrap();
        let x = layout.line_caret_positions(0).iter()
            .find(|point| point.offset == offset).unwrap().x;
        let position = transform.transform_point(Offset::new(x, size.height * 0.5));
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Up { 0 } else { PRIMARY_POINTER_BUTTON },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: Default::default(),
                phase,
                position,
            },
            self.time,
        );
    }

    fn selection(&self) -> TextSelection {
        self.runtime.tree().selectable_text_editing_value(self.label).unwrap().1
    }

    fn handles(&self) -> Rc<TextSelectionHandlesState> {
        self.runtime.tree().selectable_region_handles_state(self.label).unwrap()
    }

    fn visible(&self, key: &str) -> bool {
        self.runtime.tree().element_with_key(&key.into()).is_some()
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.frame(160);
        }
    }
}

#[test]
fn android_waits_for_release_while_ios_shows_handles_during_a_long_press() {
    for platform in [TargetPlatform::Android, TargetPlatform::Ios] {
        let android = platform == TargetPlatform::Android;
        let mut scene = Scene::new(platform);
        assert!(!scene.visible("start") && !scene.visible("end") && !scene.visible("toolbar"));
        scene.pointer(PointerPhase::Down, 2);
        scene.frame(500);
        scene.settle();
        assert_eq!(scene.selection(), TextSelection::new(0, 3));
        assert_eq!(scene.visible("start"), !android);
        assert_eq!(scene.visible("end"), !android);
        assert!(!scene.visible("toolbar"));
        if !android {
            assert_eq!(scene.handles().individual_handle_opacities(), Some((1., Some(1.))));
        }

        let old_end = scene.handles().handles().and_then(|handles| handles.end);
        scene.pointer(PointerPhase::Move, 8);
        scene.settle();
        assert_eq!(scene.selection(), TextSelection::new(0, 11));
        assert_eq!(scene.visible("start"), !android);
        assert_eq!(scene.visible("end"), !android);
        assert!(!scene.visible("toolbar"));
        if let Some(old_end) = old_end {
            let new_end = scene.handles().handles().unwrap().end.unwrap();
            assert!(new_end.anchor.x > old_end.anchor.x);
            assert_eq!(scene.handles().individual_handle_opacities(), Some((1., Some(1.))));
        }

        scene.pointer(PointerPhase::Up, 8);
        scene.settle();
        assert_eq!(scene.selection(), TextSelection::new(0, 11));
        assert!(scene.visible("start") && scene.visible("end") && scene.visible("toolbar"));
        assert_eq!(scene.handles().individual_handle_opacities(), Some((1., Some(1.))));
    }
}

#[test]
fn android_builds_both_handles_before_the_toolbar() {
    let mut scene = Scene::new(TargetPlatform::Android);
    scene.pointer(PointerPhase::Down, 2);
    scene.frame(500);
    assert!(scene.builds.borrow().is_empty());
    scene.pointer(PointerPhase::Up, 2);
    scene.settle();
    assert_eq!(&*scene.builds.borrow(), &["handle", "handle", "contextMenu"]);
}
