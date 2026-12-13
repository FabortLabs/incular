//! Mounted selection-region handles: Android and iOS hold/release order.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Alignment, Constraints, TargetPlatform, TextDirection};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size,
    time::Instant,
};
use incular_runtime::Runtime;
use incular_text::{TextSelection, TextStyle};
use incular_widgets::{
    Align, Column, Directionality, Positioned, SelectableRegion, SelectionAreaController,
    SelectionHandleType, SizedBox, Text, TextContextMenu, TextMagnifierConfiguration,
    TextSelectionHandlesState, Widget, internal::ElementId,
};

struct Scene {
    runtime: Runtime,
    label: ElementId,
    time: Instant,
    size: Size,
    builds: Rc<RefCell<Vec<&'static str>>>,
    menu: Rc<RefCell<Option<TextContextMenu>>>,
}

impl Scene {
    fn new(platform: TargetPlatform) -> Self {
        let text = Widget::from(Text::new("How are you?")).with_key("text");
        Self::mount(
            platform,
            Align::new(Alignment::CENTER, text).into(),
            "text",
            |region| region,
        )
    }

    fn mount(
        platform: TargetPlatform,
        text: Widget,
        label_key: &str,
        wrap: impl FnOnce(Widget) -> Widget,
    ) -> Self {
        Self::mount_configured(platform, text, label_key, wrap, |region| region)
    }

    fn mount_configured(
        platform: TargetPlatform,
        text: Widget,
        label_key: &str,
        wrap: impl FnOnce(Widget) -> Widget,
        configure: impl FnOnce(SelectableRegion) -> SelectableRegion,
    ) -> Self {
        Self::mount_configured_with_toolbar(platform, text, label_key, wrap, configure, true)
    }

    fn mount_configured_with_toolbar(
        platform: TargetPlatform,
        text: Widget,
        label_key: &str,
        wrap: impl FnOnce(Widget) -> Widget,
        configure: impl FnOnce(SelectableRegion) -> SelectableRegion,
        toolbar: bool,
    ) -> Self {
        let builds = Rc::new(RefCell::new(Vec::new()));
        let menu = Rc::new(RefCell::new(None));
        let mut region = SelectableRegion::new(text).selection_handle_builder({
            let builds = Rc::clone(&builds);
            move |_, handle| {
                builds.borrow_mut().push("handle");
                let key = match handle.handle_type {
                    SelectionHandleType::Left => "start",
                    SelectionHandleType::Right => "end",
                    SelectionHandleType::Collapsed => "collapsed",
                };
                let rect = handle.rect();
                Widget::from(
                    Positioned::new(SizedBox::from_size(rect.size))
                        .left(rect.origin.x)
                        .top(rect.origin.y),
                )
                .with_key(key)
            }
        });
        if toolbar {
            region = region.context_menu_builder({
                let builds = Rc::clone(&builds);
                let observed = Rc::clone(&menu);
                move |_, menu| {
                    builds.borrow_mut().push("contextMenu");
                    *observed.borrow_mut() = Some(menu.clone());
                    Widget::from(SizedBox::shrink()).with_key("toolbar")
                }
            });
        }
        let mut runtime = Runtime::new(
            Directionality::new(TextDirection::Ltr, wrap(configure(region).into())).into(),
        )
        .unwrap();
        runtime.set_text_target_platform(platform);
        runtime.set_clipboard(Box::<incular_platform::MemoryClipboard>::default());
        let time = Instant::now();
        let size = Size::new(800., 600.);
        let mut environment = runtime.environment();
        environment.viewport = size;
        runtime.set_environment(environment);
        runtime
            .run_frame_at(Constraints::tight(size), time)
            .unwrap();
        let label = runtime.tree().element_with_key(&label_key.into()).unwrap();
        Self {
            runtime,
            label,
            time,
            size,
            builds,
            menu,
        }
    }

    fn frame(&mut self, millis: u64) {
        self.time += Duration::from_millis(millis);
        self.runtime
            .run_frame_at(Constraints::tight(self.size), self.time)
            .unwrap();
    }

    fn resize(&mut self, size: Size) {
        self.size = size;
        let mut environment = self.runtime.environment();
        environment.viewport = size;
        self.runtime.set_environment(environment);
        self.settle();
    }

    fn position(&self, label: ElementId, offset: usize, tip: bool) -> Offset {
        let tree = self.runtime.tree();
        let (transform, _) = tree.element_geometry(label).unwrap();
        let layout = tree.text_layout(tree.render_id(label).unwrap()).unwrap();
        let line = &layout.lines[0];
        let x = layout
            .line_caret_positions(0)
            .iter()
            .find(|point| point.offset == offset)
            .unwrap()
            .x;
        transform.transform_point(Offset::new(
            x,
            line.top + line.height * if tip { 1. } else { 0.5 },
        ))
    }

    fn pointer(&mut self, phase: PointerPhase, offset: usize) {
        self.pointer_at(phase, self.position(self.label, offset, false));
    }

    fn pointer_at(&mut self, phase: PointerPhase, position: Offset) {
        self.pointer_kind_at(phase, position, PointerDeviceKind::Touch);
    }

    fn pointer_kind_at(&mut self, phase: PointerPhase, position: Offset, kind: PointerDeviceKind) {
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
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
            self.time,
        );
    }

    fn selection(&self) -> TextSelection {
        self.runtime
            .tree()
            .selectable_text_editing_value(self.label)
            .unwrap()
            .1
    }

    fn handles(&self) -> Rc<TextSelectionHandlesState> {
        self.runtime
            .tree()
            .selectable_region_handles_state(self.label)
            .unwrap()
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
            assert_eq!(
                scene.handles().individual_handle_opacities(),
                Some((1., Some(1.)))
            );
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
            assert_eq!(
                scene.handles().individual_handle_opacities(),
                Some((1., Some(1.)))
            );
        }

        scene.pointer(PointerPhase::Up, 8);
        scene.settle();
        assert_eq!(scene.selection(), TextSelection::new(0, 11));
        assert!(scene.visible("start") && scene.visible("end") && scene.visible("toolbar"));
        assert_eq!(
            scene.handles().individual_handle_opacities(),
            Some((1., Some(1.)))
        );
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
    assert_eq!(
        &*scene.builds.borrow(),
        &["handle", "handle", "contextMenu"]
    );
}

fn paragraphs() -> [Widget; 3] {
    let label = |key: &'static str, text| {
        Widget::from(
            Text::new(text).style(TextStyle::new().font_family("monospace").font_size(48.)),
        )
        .with_key(key)
    };
    [
        label("first", "How are you?"),
        label("second", "Good, and you?"),
        label("third", "Fine, thank you."),
    ]
}

fn start_word_selection(scene: &mut Scene, offset: usize) {
    scene.pointer(PointerPhase::Down, offset);
    scene.frame(500);
    scene.pointer(PointerPhase::Up, offset);
    scene.settle();
}

#[test]
fn start_and_end_handles_are_draggable_in_a_region_smaller_than_the_window() {
    for start in [true, false] {
        let [first, second, third] = paragraphs();
        let mut scene = Scene::mount(TargetPlatform::Android, second, "second", |selectable| {
            Column::new([first, selectable, third]).into()
        });
        start_word_selection(&mut scene, 7);
        assert_eq!(scene.selection(), TextSelection::new(6, 9));
        let handles = scene.handles().handles().unwrap();
        let grab = if start {
            handles.start
        } else {
            handles.end.unwrap()
        }
        .anchor;
        scene.pointer_at(PointerPhase::Down, grab);
        let next = scene.position(scene.label, 11, true);
        scene.pointer_at(PointerPhase::Move, next);
        scene.frame(16);
        assert_eq!(
            scene.selection(),
            if start {
                TextSelection::new(11, 9)
            } else {
                TextSelection::new(6, 11)
            }
        );
        scene.pointer_at(PointerPhase::Up, next);
    }
}

#[test]
fn drag_the_start_handle_into_earlier_paragraphs() {
    let mut scene = Scene::mount(
        TargetPlatform::Android,
        Column::new(paragraphs()).into(),
        "third",
        |region| region,
    );
    start_word_selection(&mut scene, 7);
    assert_eq!(scene.selection(), TextSelection::new(6, 11));
    let start = scene.handles().handles().unwrap().start.anchor;
    scene.pointer_at(PointerPhase::Down, start);
    for (key, offset) in [("second", 5), ("first", 6)] {
        let label = scene.runtime.tree().element_with_key(&key.into()).unwrap();
        let next = scene.position(label, offset, true);
        scene.pointer_at(PointerPhase::Move, next);
        scene.frame(16);
        let tree = scene.runtime.tree();
        let selection = |key: &str| {
            tree.retained_paragraph_selections(tree.element_with_key(&key.into()).unwrap())
        };
        assert_eq!(selection("third"), [TextSelection::new(0, 11)]);
        if key == "second" {
            assert_eq!(selection("second"), [TextSelection::new(5, 14)]);
            assert!(selection("first").is_empty());
        } else {
            assert_eq!(selection("second"), [TextSelection::new(0, 14)]);
            assert_eq!(selection("first"), [TextSelection::new(6, 12)]);
        }
    }
    scene.pointer_at(
        PointerPhase::Up,
        scene.position(
            scene
                .runtime
                .tree()
                .element_with_key(&"first".into())
                .unwrap(),
            6,
            true,
        ),
    );
}

#[test]
fn dragging_through_the_other_handle_keeps_the_original_directed_edge() {
    for start in [true, false] {
        let mut scene = Scene::mount(
            TargetPlatform::Android,
            Column::new(paragraphs()).into(),
            "third",
            |region| region,
        );
        start_word_selection(&mut scene, 7);
        assert_eq!(scene.selection(), TextSelection::new(6, 11));
        let handles = scene.handles().handles().unwrap();
        let grab = if start {
            handles.start
        } else {
            handles.end.unwrap()
        }
        .anchor;
        scene.pointer_at(PointerPhase::Down, grab);
        let sequence = if start {
            [(14, 14, 11), (4, 4, 11)]
        } else {
            [(4, 6, 4), (12, 6, 12)]
        };
        let mut next = grab;
        for (offset, base, extent) in sequence {
            next = scene.position(scene.label, offset, true);
            scene.pointer_at(PointerPhase::Move, next);
            scene.frame(16);
            assert_eq!(scene.selection(), TextSelection::new(base, extent));
        }
        scene.pointer_at(PointerPhase::Up, next);
        assert_eq!(
            scene
                .runtime
                .tree()
                .selectable_region_status_notifier(scene.label)
                .unwrap()
                .value(),
            incular_widgets::SelectableRegionSelectionStatus::Finalized
        );
    }
}

#[test]
fn word_selection_clicks_the_haptic_channel_and_only_android_vibrates_during_drag() {
    use incular_platform::HapticFeedbackType::SelectionClick;

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let text = Widget::from(
            Text::new("How are you?")
                .style(TextStyle::new().font_family("monospace").font_size(48.)),
        )
        .with_key("text");
        let mut scene = Scene::mount(platform, text, "text", |region| region);
        let observed = Rc::new(RefCell::new(Vec::new()));
        scene.runtime.set_haptic_feedback_handler(Some(Rc::new({
            let observed = Rc::clone(&observed);
            move |event| observed.borrow_mut().push(event)
        })));
        start_word_selection(&mut scene, 6);
        assert_eq!(scene.selection(), TextSelection::new(4, 7));
        assert_eq!(&*observed.borrow(), &[SelectionClick], "{platform:?}");
        observed.borrow_mut().clear();

        let end = scene.handles().handles().unwrap().end.unwrap().anchor;
        scene.pointer_at(PointerPhase::Down, end);
        let next = scene.position(scene.label, 8, true);
        scene.pointer_at(PointerPhase::Move, next);
        scene.frame(16);
        assert_eq!(scene.selection(), TextSelection::new(4, 8));
        let expected: &[_] = if platform == TargetPlatform::Android {
            &[SelectionClick]
        } else {
            &[]
        };
        assert_eq!(observed.borrow().as_slice(), expected, "{platform:?}");

        // Repeated input on the same grapheme must not vibrate again.
        scene.pointer_at(PointerPhase::Move, next);
        scene.frame(16);
        scene.pointer_at(PointerPhase::Up, next);
        assert_eq!(observed.borrow().as_slice(), expected, "{platform:?}");
    }
}

fn press_toolbar_button(mut scene: Scene, index: usize) -> Scene {
    let item = scene.menu.borrow().as_ref().unwrap().button_items[index].clone();
    item.press();
    let mut application = incular_runtime::Application::from_runtime(scene.runtime, |_| {});
    application.process_runtime_work_at(scene.time);
    scene.runtime = application.into_runtime();
    scene.settle();
    scene
}

#[test]
fn mobile_copy_and_select_all_preserve_or_remove_the_correct_handles() {
    use incular_platform::{TransferFormat, TransferReadRequest};
    use incular_widgets::ContextMenuButtonType as Button;

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
    ] {
        let mut scene = Scene::new(platform);
        start_word_selection(&mut scene, 6);
        assert_eq!(scene.selection(), TextSelection::new(4, 7));
        assert!(scene.visible("start") && scene.visible("end"));
        assert_eq!(
            scene.menu.borrow().as_ref().unwrap().button_items[0].button_type(),
            Button::Copy
        );
        let mut scene = press_toolbar_button(scene, 0);
        let preserves = platform == TargetPlatform::Ios;
        assert_eq!(scene.visible("start"), preserves, "{platform:?}");
        assert_eq!(scene.visible("end"), preserves, "{platform:?}");
        assert!(!scene.visible("toolbar"));
        if preserves {
            assert_eq!(scene.selection(), TextSelection::new(4, 7));
        } else {
            assert!(
                scene
                    .runtime
                    .tree()
                    .retained_paragraph_selections(scene.label)
                    .is_empty()
            );
        }
        let data = scene
            .runtime
            .read_clipboard(TransferReadRequest::format(TransferFormat::PlainText))
            .unwrap();
        assert_eq!(data.plain_text_value().unwrap().as_deref(), Some("are"));

        let mut scene = Scene::new(platform);
        start_word_selection(&mut scene, 6);
        let index = if platform == TargetPlatform::Android {
            2
        } else {
            1
        };
        assert_eq!(
            scene.menu.borrow().as_ref().unwrap().button_items[index].button_type(),
            Button::SelectAll
        );
        let scene = press_toolbar_button(scene, index);
        assert_eq!(scene.selection(), TextSelection::new(0, 12));
        assert!(scene.visible("start") && scene.visible("end") && scene.visible("toolbar"));
    }
}

#[test]
fn orientation_change_hides_the_mobile_toolbar_and_only_android_hides_handles() {
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::Fuchsia,
    ] {
        let mut scene = Scene::new(platform);
        start_word_selection(&mut scene, 6);
        assert_eq!(scene.selection(), TextSelection::new(4, 7));
        assert!(scene.visible("toolbar") && scene.visible("start") && scene.visible("end"));
        scene.resize(Size::new(1000., 750.));
        assert!(scene.visible("toolbar"), "landscape resize is not rotation");

        scene.resize(Size::new(1800., 2400.));
        assert_eq!(scene.selection(), TextSelection::new(4, 7));
        assert_eq!(
            scene.visible("toolbar"),
            platform == TargetPlatform::Fuchsia
        );
        assert_eq!(scene.visible("start"), platform != TargetPlatform::Android);
        assert_eq!(scene.visible("end"), platform != TargetPlatform::Android);
    }
}

#[test]
fn dragging_a_selectable_handle_mounts_updates_and_dismisses_its_magnifier() {
    const TEXT: &str = "Monkeys and rabbits in my soup";
    for finish in [PointerPhase::Up, PointerPhase::Cancel] {
        let info = Rc::new(RefCell::new(None));
        let magnifier = TextMagnifierConfiguration::new({
            let info = Rc::clone(&info);
            move |current| {
                *info.borrow_mut() = Some(current);
                Some(Widget::from(SizedBox::from_size(Size::new(20., 10.))).with_key("lens"))
            }
        });
        let mut scene = Scene::mount_configured(
            TargetPlatform::Android,
            Widget::from(Text::new(TEXT)).with_key("text"),
            "text",
            |region| region,
            |region| region.magnifier_configuration(magnifier),
        );
        let at =
            |scene: &Scene, offset| scene.position(scene.label, offset, true) - Offset::new(0., 2.);
        scene.pointer_at(PointerPhase::Down, at(&scene, TEXT.len() / 2));
        scene.frame(500);
        scene.pointer_at(PointerPhase::Up, at(&scene, TEXT.len() / 2));
        scene.frame(500);
        scene.settle();
        assert_eq!(scene.selection(), TextSelection::new(12, 19));
        assert!(!scene.visible("lens"));

        let original = scene.handles().handles().unwrap().start;
        scene.pointer_at(PointerPhase::Down, original.anchor);
        let first = at(&scene, TEXT.len() - 2);
        scene.pointer_at(PointerPhase::Move, first);
        scene.settle();
        assert!(scene.visible("lens"));
        let first_info = info.borrow().unwrap();
        assert_eq!(first_info.global_gesture_position, first);
        assert_eq!(first_info.current_line_boundaries, first_info.field_bounds);
        let first_handle = scene.handles().handles().unwrap().end.unwrap();
        assert_eq!(
            first_info.caret_rect.size,
            Size::new(0., first_handle.line_height)
        );
        assert_eq!(
            first_info.caret_rect.origin + Offset::new(0., first_handle.line_height),
            first_handle.anchor
        );

        let second = at(&scene, TEXT.len());
        scene.pointer_at(PointerPhase::Move, second);
        scene.settle();
        assert!(scene.visible("lens"));
        let second_info = info.borrow().unwrap();
        assert_eq!(second_info.global_gesture_position, second);
        assert_ne!(second_info.caret_rect, first_info.caret_rect);
        scene.pointer_at(finish, second);
        scene.settle();
        assert!(!scene.visible("lens"));
    }
}

#[test]
fn pointer_selection_changes_report_plain_text_including_a_collapsed_range() {
    let controller = SelectionAreaController::new();
    let recorded = Rc::new(RefCell::new(Vec::new()));
    controller.set_selection_changed_listener({
        let recorded = Rc::clone(&recorded);
        move |content| {
            recorded
                .borrow_mut()
                .push(content.map(|text| text.plain_text))
        }
    });
    let style = TextStyle::new().font_family("monospace").font_size(48.);
    let text = Widget::from(Text::new("How are you").style(style)).with_key("text");
    let mut scene = Scene::mount_configured(
        TargetPlatform::Android,
        Align::new(Alignment::CENTER, text).into(),
        "text",
        |region| region,
        |region| region.controller(controller.clone()),
    );
    let mouse = |scene: &mut Scene, phase, offset| {
        let point = scene.position(scene.label, offset, true) - Offset::new(0., 2.);
        scene.pointer_kind_at(phase, point, PointerDeviceKind::Mouse);
    };
    let last = |text: Option<&str>| {
        assert_eq!(
            recorded.borrow().last().map(|value| value.as_deref()),
            Some(text),
        );
    };

    mouse(&mut scene, PointerPhase::Down, 4);
    assert!(recorded.borrow().is_empty());
    mouse(&mut scene, PointerPhase::Move, 7);
    last(Some("are"));
    mouse(&mut scene, PointerPhase::Move, 10);
    last(Some("are yo"));
    let calls_before_up = recorded.borrow().len();
    mouse(&mut scene, PointerPhase::Up, 10);
    assert_eq!(recorded.borrow().len(), calls_before_up);

    mouse(&mut scene, PointerPhase::Down, 3);
    mouse(&mut scene, PointerPhase::Up, 3);
    scene.frame(400);
    last(Some(""));
    mouse(&mut scene, PointerPhase::Down, 3);
    mouse(&mut scene, PointerPhase::Move, 0);
    last(Some("How"));
    mouse(&mut scene, PointerPhase::Up, 0);
    last(Some("How"));

    for phase in [PointerPhase::Down, PointerPhase::Up, PointerPhase::Down] {
        mouse(&mut scene, phase, 6);
    }
    last(Some("are"));
    mouse(&mut scene, PointerPhase::Up, 6);
    scene.frame(400);
    mouse(&mut scene, PointerPhase::Down, 0);
    mouse(&mut scene, PointerPhase::Up, 0);
    scene.frame(400);
    last(Some(""));

    scene.pointer(PointerPhase::Down, 1);
    scene.frame(500);
    last(Some("How"));
    scene.pointer(PointerPhase::Move, 5);
    last(Some("How are"));
    scene.pointer(PointerPhase::Up, 5);
    scene.settle();
    last(Some("How are"));

    scene.pointer(PointerPhase::Down, 9);
    scene.frame(500);
    last(Some("you"));
    scene.pointer(PointerPhase::Up, 9);
    scene.settle();
    let handles = scene.handles().handles().unwrap();
    let start = scene.position(scene.label, 4, true);
    let end = scene.position(scene.label, 6, true);
    scene.pointer_at(PointerPhase::Down, handles.start.anchor);
    scene.pointer_at(PointerPhase::Move, start);
    last(Some("are you"));
    scene.pointer_at(PointerPhase::Up, start);
    scene.settle();
    scene.pointer_at(PointerPhase::Down, handles.end.unwrap().anchor);
    scene.pointer_at(PointerPhase::Move, end);
    last(Some("ar"));
    scene.pointer_at(PointerPhase::Up, end);

    let region = scene
        .runtime
        .tree()
        .selectable_text_region(scene.label)
        .unwrap();
    assert!(scene.runtime.clear_selectable_region_selection(region));
    last(None);
}

fn resize_selection_scene(platform: TargetPlatform) -> Scene {
    let label = Widget::from(Text::new("How are you doing today? Good, and you?")).with_key("text");
    Scene::mount(
        platform,
        Align::new(Alignment::CENTER, label).into(),
        "text",
        |region| region,
    )
}

fn mouse_at_text_offset(scene: &mut Scene, phase: PointerPhase, offset: usize) {
    let point = scene.position(scene.label, offset, true) - Offset::new(0., 2.);
    scene.pointer_kind_at(phase, point, PointerDeviceKind::Mouse);
}

#[test]
fn a_moved_paragraph_recomputes_selection_rects_before_the_next_mouse_drag() {
    const END: usize = "How are you doing today? Good, and you?".len();
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let mut scene = resize_selection_scene(platform);
        let position_before_resize = scene.position(scene.label, 2, true);
        let drag_to_end = |scene: &mut Scene| {
            mouse_at_text_offset(scene, PointerPhase::Down, 2);
            scene.frame(16);
            mouse_at_text_offset(scene, PointerPhase::Move, END);
            scene.frame(16);
            assert_eq!(
                scene.selection(),
                TextSelection::new(2, END),
                "{platform:?}"
            );
            mouse_at_text_offset(scene, PointerPhase::Up, END);
            scene.settle();
            assert_eq!(
                scene.selection(),
                TextSelection::new(2, END),
                "{platform:?}"
            );
        };
        drag_to_end(&mut scene);
        scene.resize(Size::new(800., 400.));
        assert_eq!(
            scene.position(scene.label, 2, true),
            position_before_resize - Offset::new(0., 100.),
            "{platform:?}",
        );
        let left = scene.position(scene.label, 0, true) - Offset::new(0., 2.);
        let tree = scene.runtime.tree();
        assert_eq!(
            tree.selectable_text_at(left),
            Some(scene.label),
            "{platform:?}, point {left:?} bounds {:?} inner {:?}",
            tree.element_bounds(scene.label),
            tree.selectable_text_at(left + Offset::new(0.1, 0.)),
        );
        mouse_at_text_offset(&mut scene, PointerPhase::Down, 0);
        scene.settle();
        mouse_at_text_offset(&mut scene, PointerPhase::Up, 0);
        scene.frame(400);
        assert_eq!(
            scene
                .runtime
                .tree()
                .retained_paragraph_selections(scene.label),
            [TextSelection::collapsed(0)],
            "{platform:?}",
        );
        drag_to_end(&mut scene);
    }
}

#[test]
fn a_moved_paragraph_recomputes_word_hit_boxes_after_explicit_selection_clear() {
    let mut scene = resize_selection_scene(TargetPlatform::Android);
    let select_good = |scene: &mut Scene| {
        for phase in [
            PointerPhase::Down,
            PointerPhase::Up,
            PointerPhase::Down,
            PointerPhase::Up,
        ] {
            mouse_at_text_offset(scene, phase, 27);
            scene.frame(16);
        }
        scene.settle();
        assert_eq!(
            scene
                .runtime
                .tree()
                .retained_paragraph_selections(scene.label),
            [TextSelection::new(25, 29)],
        );
    };
    select_good(&mut scene);
    scene.resize(Size::new(800., 400.));
    let region = scene
        .runtime
        .tree()
        .selectable_text_region(scene.label)
        .unwrap();
    assert!(scene.runtime.clear_selectable_region_selection(region));
    scene.frame(400);
    assert!(
        scene
            .runtime
            .tree()
            .retained_paragraph_selections(scene.label)
            .is_empty()
    );
    select_good(&mut scene);
}

fn page_view_competes_with_selection(platform: TargetPlatform, axis: incular_config::Axis) {
    use incular_config::Axis;
    use incular_widgets::{Center, PageController, PageView};

    const TEXT: &str = "abc def ghi jkl mno pqr stu vwx yz";
    let page = PageController::new();
    let label = Widget::from(Text::new(TEXT)).with_key("text");
    // The upstream fixture uses empty selection handles, so the second
    // drag competes against the region rather than an overlaid handle.
    let region = SelectableRegion::new(label);
    let view = PageView::new([
        Widget::from(Center::new(region)),
        Center::new(Text::new("Page 2")).into(),
    ])
    .controller(page.clone())
    .scroll_direction(axis);
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
    runtime.set_text_target_platform(platform);
    let size = Size::new(800., 600.);
    let mut time = Instant::now();
    runtime
        .run_frame_at(Constraints::tight(size), time)
        .unwrap();
    let label = runtime.tree().element_with_key(&"text".into()).unwrap();
    let point = |runtime: &Runtime, offset| {
        let tree = runtime.tree();
        let (transform, _) = tree.element_geometry(label).unwrap();
        let layout = tree.text_layout(tree.render_id(label).unwrap()).unwrap();
        let x = layout
            .line_caret_positions(0)
            .iter()
            .find(|stop| stop.offset == offset)
            .unwrap()
            .x;
        let line = &layout.lines[0];
        transform.transform_point(Offset::new(x, line.top + line.height - 2.))
    };
    let g = point(&runtime, TEXT.find('g').unwrap());
    let p = point(&runtime, TEXT.find('p').unwrap());
    let send = |runtime: &mut Runtime, time: &mut Instant, pointer, phase, position| {
        *time += Duration::from_millis(16);
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                phase,
                pointer,
                device: 1,
                position,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: Default::default(),
            },
            *time,
        );
        runtime
            .run_frame_at(Constraints::tight(size), *time)
            .unwrap();
    };
    for (pointer, phase, position) in [
        (1, PointerPhase::Down, g),
        (1, PointerPhase::Up, g),
        (2, PointerPhase::Down, g),
        (2, PointerPhase::Move, p),
        (2, PointerPhase::Up, p),
    ] {
        send(&mut runtime, &mut time, pointer, phase, position);
    }
    for _ in 0..50 {
        time += Duration::from_millis(16);
        runtime
            .run_frame_at(Constraints::tight(size), time)
            .unwrap();
    }
    assert_eq!(
        runtime.tree().retained_paragraph_selections(label),
        [TextSelection::new(
            TEXT.find('g').unwrap(),
            TEXT.find('p').unwrap() + 3
        ),],
        "{platform:?} {axis:?}"
    );
    assert_eq!(page.page(), Some(0.), "{platform:?} {axis:?}");

    let bounds = runtime.tree().element_bounds(label).unwrap();
    let middle = bounds.origin + Offset::new(bounds.size.width / 2., bounds.size.height / 2.);
    let start = if axis == Axis::Horizontal {
        Offset::new(bounds.origin.x + bounds.size.width - 0.1, middle.y)
    } else {
        middle
    };
    send(&mut runtime, &mut time, 3, PointerPhase::Down, start);
    let displacements = if axis == Axis::Horizontal {
        [
            Offset::new(-200., 0.),
            Offset::new(-300., 0.),
            Offset::new(-400., 0.),
            Offset::new(-500., 0.),
        ]
    } else {
        [
            Offset::new(0., -200.),
            Offset::new(5., -300.),
            Offset::new(-10., -400.),
            Offset::new(0., -500.),
        ]
    };
    for displacement in displacements {
        send(
            &mut runtime,
            &mut time,
            3,
            PointerPhase::Move,
            start + displacement,
        );
    }
    send(
        &mut runtime,
        &mut time,
        3,
        PointerPhase::Up,
        start + displacements[3],
    );
    for _ in 0..80 {
        time += Duration::from_millis(16);
        runtime
            .run_frame_at(Constraints::tight(size), time)
            .unwrap();
    }
    assert_eq!(page.page(), Some(1.), "{platform:?} {axis:?}");
}

#[test]
fn horizontal_ios_page_scroll_yields_to_double_touch_selection_but_not_plain_pan() {
    page_view_competes_with_selection(TargetPlatform::Ios, incular_config::Axis::Horizontal);
}

#[test]
fn vertical_android_and_fuchsia_page_scroll_yields_to_selection_but_not_plain_pan() {
    for platform in [TargetPlatform::Android, TargetPlatform::Fuchsia] {
        page_view_competes_with_selection(platform, incular_config::Axis::Vertical);
    }
}

#[test]
fn vertical_ios_page_scroll_yields_to_double_touch_selection_but_not_plain_pan() {
    page_view_competes_with_selection(TargetPlatform::Ios, incular_config::Axis::Vertical);
}

#[test]
fn process_text_items_are_native_android_only_and_complete_a_read_only_request() {
    use incular_platform::ProcessTextAction;
    use incular_widgets::{ContextMenuButtonKind, ContextMenuButtonType};

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let mut scene = Scene::new(platform);
        scene.runtime.set_process_text_actions(vec![
            ProcessTextAction {
                id: "fakeActivity.fakeAction1".into(),
                label: "Action1".into(),
            },
            ProcessTextAction {
                id: "fakeActivity.fakeAction2".into(),
                label: "Action2".into(),
            },
        ]);
        scene.pointer(PointerPhase::Down, 6);
        scene.frame(500);
        assert_eq!(scene.selection(), TextSelection::new(4, 7));
        scene.pointer(PointerPhase::Up, 6);
        scene.settle();
        let menu = scene.menu.borrow().clone().expect("selection toolbar");
        let actions: Vec<_> = menu
            .button_items
            .iter()
            .filter(|item| item.kind() == ContextMenuButtonKind::ProcessText)
            .collect();
        if platform != TargetPlatform::Android {
            assert!(actions.is_empty(), "{platform:?}");
            continue;
        }
        assert_eq!(
            actions
                .iter()
                .map(|item| item.resolved_label())
                .collect::<Vec<_>>(),
            ["Action1", "Action2"]
        );
        let [first, second] = actions.as_slice() else {
            unreachable!()
        };
        assert_eq!(first.button_type(), ContextMenuButtonType::Custom);
        assert!(scene.runtime.take_process_text_requests().is_empty());
        first.press();
        scene.settle();
        let [request] = scene
            .runtime
            .take_process_text_requests()
            .try_into()
            .unwrap();
        assert_eq!(request.action_id, "fakeActivity.fakeAction1");
        assert_eq!(request.text, "are");
        assert!(request.read_only);
        assert!(scene.visible("toolbar"), "wait for the platform result");
        scene
            .runtime
            .complete_process_text_request(request.token, false);
        scene.settle();
        assert!(
            scene.visible("toolbar"),
            "a failed request does not dismiss the menu"
        );

        second.press();
        scene.settle();
        let [request] = scene
            .runtime
            .take_process_text_requests()
            .try_into()
            .unwrap();
        assert_eq!(request.action_id, "fakeActivity.fakeAction2");
        scene
            .runtime
            .complete_process_text_request(request.token, true);
        scene.settle();
        assert!(!scene.visible("toolbar"));
        assert!(!scene.visible("start") && !scene.visible("end"));
        assert_eq!(scene.selection(), TextSelection::new(4, 7));
        first.press();
        scene.settle();
        assert!(
            scene.runtime.take_process_text_requests().is_empty(),
            "old menu is inert"
        );
    }
}

#[test]
fn paragraph_fade_keeps_both_mounted_selection_handles_after_its_text() {
    use incular_core::Color;
    use incular_rendering::PaintCommand;
    use incular_text::TextOverflow;

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    const FONT: &str = "FlutterTest selection handles and fade";
    incular_text::register_application_font_as(FONT, std::fs::read(font).unwrap());
    let selection_color = Color::from_argb32(0xaf6694e8);
    let start_marker = Color::from_argb32(0xff398561);
    let end_marker = Color::from_argb32(0xffcf5061);
    let text = Widget::from(
        Text::new("a\na\na\na")
            .style(TextStyle::new().font_family(FONT).font_size(14.))
            .text_direction(TextDirection::Ltr)
            .selection_color(selection_color)
            .overflow(TextOverflow::Fade)
            .max_lines(Some(3)),
    )
    .with_key("fading paragraph");
    let mut scene = Scene::mount_configured(
        TargetPlatform::Ios,
        Align::new(Alignment::CENTER, SizedBox::new().width(100.).child(text)).into(),
        "fading paragraph",
        |region| region,
        |region| {
            region.selection_handle_builder(move |_, handle| {
                let (key, color) = match handle.handle_type {
                    SelectionHandleType::Left => ("fade start handle", start_marker),
                    SelectionHandleType::Right => ("fade end handle", end_marker),
                    SelectionHandleType::Collapsed => panic!("two uncollapsed endpoints"),
                };
                Widget::from(
                    incular_widgets::Stack::new([Positioned::new(
                        Widget::box_(Size::new(6., 6.), color).with_key(key),
                    )
                    .left(handle.anchor.x)
                    .top(handle.anchor.y)])
                    .fit(incular_config::StackFit::Expand)
                    .clip_behavior(incular_config::Clip::None),
                )
            })
        },
    );
    assert!(
        scene
            .runtime
            .tree_mut()
            .selectable_text_select_all(scene.label)
    );
    let tree = scene.runtime.tree();
    let bounds = tree.element_bounds(scene.label).unwrap();
    let handles = tree.selectable_region_handle_geometry(scene.label).unwrap();
    assert_eq!(handles.start.anchor, bounds.origin + Offset::new(0., 14.));
    assert_eq!(
        handles.end.unwrap().anchor,
        bounds.origin + Offset::new(14., 42.)
    );
    let handle_state = scene.handles();
    handle_state.show(handles);
    assert!(handle_state.update_individual_viewport(
        incular_widgets::TextSelectionHandleViewport {
            handles,
            start_in_viewport: true,
            end_in_viewport: true,
        },
        scene.time,
    ));
    scene.settle();
    assert_eq!(
        handle_state.individual_handle_opacities(),
        Some((1., Some(1.)))
    );

    let paint = scene
        .runtime
        .run_frame_at(Constraints::tight(scene.size), scene.time)
        .unwrap()
        .0;
    let ops = paint.commands();
    let mask = ops
        .iter()
        .position(|cmd| matches!(cmd, PaintCommand::PushShaderMask { .. }))
        .expect("maxLines requires a visible fade");
    let mask_end = mask
        + ops[mask..]
            .iter()
            .position(|cmd| matches!(cmd, PaintCommand::PopEffect))
            .expect("fade scope closes");
    assert!(
        ops[mask..mask_end]
            .iter()
            .any(|cmd| matches!(cmd, PaintCommand::GlyphRun { .. }))
    );
    let draws = |color| {
        ops.iter()
            .enumerate()
            .filter_map(move |(index, cmd)| {
                matches!(cmd, PaintCommand::Rect { color: value, .. } if *value == color)
                    .then_some(index)
            })
            .collect::<Vec<_>>()
    };
    let highlights = draws(selection_color);
    assert!(!highlights.is_empty());
    assert!(highlights.iter().all(|&index| index < mask));
    for (key, anchor, color) in [
        ("fade start handle", handles.start.anchor, start_marker),
        ("fade end handle", handles.end.unwrap().anchor, end_marker),
    ] {
        let tree = scene.runtime.tree();
        let node = tree.element_with_key(&key.into()).unwrap();
        assert!(tree.element_bounds(node).is_some());
        let mut transforms = Vec::new();
        let mut observed_anchor = None;
        for command in ops {
            match command {
                PaintCommand::PushTransform { transform } => transforms.push(*transform),
                PaintCommand::PopTransform => {
                    transforms.pop().expect("balanced transform");
                }
                PaintCommand::Rect { rect, color: value } if *value == color => {
                    observed_anchor = Some(
                        transforms
                            .iter()
                            .rev()
                            .fold(rect.origin, |point, transform| {
                                transform.transform_point(point)
                            }),
                    );
                }
                _ => {}
            }
        }
        assert_eq!(
            observed_anchor,
            Some(anchor),
            "{key} must actually paint at its endpoint"
        );
        let indices = draws(color);
        assert_eq!(indices.len(), 1, "one visible handle paint for {key}");
        assert!(
            indices[0] > mask_end,
            "{key} must never paint into the fade"
        );
    }
}

fn selection_event_scene(platform: TargetPlatform) -> (Scene, SelectionAreaController) {
    let controller = SelectionAreaController::new();
    let text = Widget::from(
        Text::new("How are you?").style(TextStyle::new().font_family("monospace").font_size(48.)),
    )
    .with_key("text");
    let scene = Scene::mount_configured(
        platform,
        Align::new(Alignment::CENTER, text).into(),
        "text",
        |region| region,
        |region| region.controller(controller.clone()),
    );
    (scene, controller)
}

#[test]
fn mouse_drag_keeps_the_first_contact_as_the_anchor_and_only_moves_the_end() {
    let (mut scene, controller) = selection_event_scene(TargetPlatform::Linux);
    let pointer = |scene: &mut Scene, phase, off| {
        let at = scene.position(scene.label, off, false);
        scene.pointer_kind_at(phase, at, PointerDeviceKind::Mouse);
    };
    pointer(&mut scene, PointerPhase::Down, 8);
    pointer(&mut scene, PointerPhase::Move, 4);
    assert_eq!(scene.selection(), TextSelection::new(8, 4));
    assert_eq!(controller.selected_text(), "are ");
    pointer(&mut scene, PointerPhase::Move, 1);
    assert_eq!(scene.selection(), TextSelection::new(8, 1));
    assert_eq!(controller.selected_text(), "ow are ");
    pointer(&mut scene, PointerPhase::Up, 1);
    scene.settle();
    assert_eq!(scene.selection(), TextSelection::new(8, 1));

    pointer(&mut scene, PointerPhase::Down, 6);
    scene.frame(500);
    pointer(&mut scene, PointerPhase::Up, 6);
    scene.frame(300);
    assert_eq!(scene.selection(), TextSelection::collapsed(6));
    assert_eq!(
        controller.selection().status,
        incular_widgets::SelectionStatus::Collapsed
    );
}

#[test]
fn a_double_activation_selects_the_containing_word_with_mouse_or_touch() {
    for kind in [PointerDeviceKind::Mouse, PointerDeviceKind::Touch] {
        let (mut scene, controller) = selection_event_scene(TargetPlatform::Android);
        let at = scene.position(scene.label, 5, false);
        scene.pointer_kind_at(PointerPhase::Down, at, kind);
        scene.frame(5);
        scene.pointer_kind_at(PointerPhase::Up, at, kind);
        scene.frame(100);
        scene.pointer_kind_at(PointerPhase::Down, at, kind);
        scene.frame(5);
        scene.pointer_kind_at(PointerPhase::Up, at, kind);
        scene.settle();
        assert_eq!(scene.selection(), TextSelection::new(4, 7), "{kind:?}");
        assert_eq!(controller.selected_text(), "are", "{kind:?}");
    }
}

#[test]
fn touch_drag_waits_for_a_long_press_and_extends_by_whole_words_after_it() {
    let (mut scene, controller) = selection_event_scene(TargetPlatform::Android);
    scene.pointer(PointerPhase::Down, 5);
    scene.frame(20);
    scene.pointer(PointerPhase::Move, 10);
    scene.pointer(PointerPhase::Up, 10);
    scene.settle();
    assert!(!controller.selection().has_selection());

    scene.pointer(PointerPhase::Down, 5);
    scene.frame(500);
    assert_eq!(controller.selected_text(), "are");
    assert_eq!(scene.selection(), TextSelection::new(4, 7));
    scene.pointer(PointerPhase::Move, 9);
    scene.pointer(PointerPhase::Up, 9);
    scene.settle();
    assert_eq!(controller.selected_text(), "are you");
    assert_eq!(scene.selection(), TextSelection::new(4, 11));
}

#[test]
fn a_canceled_long_press_preserves_its_selected_word_without_notifying_clear() {
    let (mut scene, controller) = selection_event_scene(TargetPlatform::Android);
    let changes = Rc::new(RefCell::new(Vec::new()));
    controller.set_selection_changed_listener({
        let changes = changes.clone();
        move |value| changes.borrow_mut().push(value.map(|text| text.plain_text))
    });
    scene.pointer(PointerPhase::Down, 5);
    scene.frame(500);
    assert_eq!(scene.selection(), TextSelection::new(4, 7));
    scene.pointer(PointerPhase::Cancel, 5);
    scene.settle();
    assert_eq!(scene.selection(), TextSelection::new(4, 7));
    assert_eq!(*changes.borrow(), [Some("are".to_owned())]);
}

#[test]
fn both_handles_mount_at_the_texts_outer_selection_edges() {
    let label = Widget::from(Text::new("Boundary").style(TextStyle::new().font_size(44.)))
        .with_key("boundary text");
    let mut scene = Scene::mount(
        TargetPlatform::Android,
        Align::new(Alignment::CENTER, label).into(),
        "boundary text",
        |region| region,
    );
    scene.pointer(PointerPhase::Down, 3);
    scene.frame(500);
    scene.pointer(PointerPhase::Up, 3);
    scene.settle();
    assert_eq!(scene.selection(), TextSelection::new(0, 8));
    let handles = scene.handles().handles().unwrap();
    let x_start = scene.position(scene.label, 0, true).x;
    let x_end = scene.position(scene.label, 8, true).x;
    assert!((handles.start.anchor.x - x_start).abs() < 0.01);
    assert!((handles.end.unwrap().anchor.x - x_end).abs() < 0.01);
    let tree = scene.runtime.tree();
    for (key, handle) in [("start", handles.start), ("end", handles.end.unwrap())] {
        let id = tree.element_with_key(&key.into()).unwrap();
        let actual = tree.element_bounds(id).unwrap();
        let expected = handle.rect();
        assert!(
            (actual.origin.x - expected.origin.x).abs() < 0.01,
            "{key}: {actual:?}"
        );
        assert!(
            (actual.origin.y - expected.origin.y).abs() < 0.01,
            "{key}: {actual:?}"
        );
        assert_eq!(actual.size, expected.size);
    }
    assert_eq!(
        scene.handles().individual_handle_opacities(),
        Some((1., Some(1.)))
    );
    tree.verify_invariants().unwrap();
}

#[test]
fn an_interactive_toolbar_wins_a_tap_where_it_overlaps_a_selection_handle() {
    use incular_widgets::{GestureDetector, HitTestBehavior};
    use std::cell::Cell;

    let hits = Rc::new(Cell::new(0));
    let label = Widget::from(Text::new("How are you?")).with_key("overlap text");
    let mut scene = Scene::mount_configured(
        TargetPlatform::Android,
        Align::new(Alignment::CENTER, label).into(),
        "overlap text",
        |region| region,
        |region| {
            region.context_menu_builder({
                let hits = hits.clone();
                move |_, _| {
                    let hits = hits.clone();
                    Widget::from(
                        GestureDetector::new(SizedBox::expand())
                            .behavior(HitTestBehavior::Opaque)
                            .on_tap(move || hits.set(hits.get() + 1)),
                    )
                    .with_key("overlap toolbar")
                }
            })
        },
    );
    scene.pointer(PointerPhase::Down, 5);
    scene.frame(500);
    scene.pointer(PointerPhase::Up, 5);
    scene.settle();
    let selected = scene.selection();
    assert_eq!(selected, TextSelection::new(4, 7));
    let handle = scene.handles().handles().unwrap().start.rect();
    let where_they_overlap =
        handle.origin + Offset::new(handle.size.width * 0.5, handle.size.height * 0.5);
    assert!(
        scene
            .handles()
            .hit_test_endpoint(where_they_overlap)
            .is_some(),
        "the tap must actually overlap the handle"
    );
    let tree = scene.runtime.tree();
    let toolbar = tree.element_with_key(&"overlap toolbar".into()).unwrap();
    let hit = tree.pointer_hit_test(where_they_overlap);
    let mut target = hit.target().and_then(|id| tree.element_for_render(id));
    let before = target;
    while target.is_some() && target != Some(toolbar) {
        target = target.and_then(|id| tree.parent(id));
    }
    assert_eq!(
        target,
        Some(toolbar),
        "top retained hit {before:?}; {hit:?}"
    );
    assert_eq!(hits.get(), 0);
    scene.pointer_at(PointerPhase::Down, where_they_overlap);
    scene.frame(20);
    scene.pointer_at(PointerPhase::Up, where_they_overlap);
    scene.settle();
    assert_eq!(hits.get(), 1);
    assert_eq!(scene.selection(), selected);
}

#[test]
fn a_fully_selected_line_keeps_both_handles_on_the_viewport_edges() {
    const FAMILY: &str = "Pinned full width selection Ahem";
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH") else {
        return;
    };
    incular_text::register_application_font_as(FAMILY, std::fs::read(path).unwrap());
    let label = Widget::from(
        Text::new("abcdefghij").style(TextStyle::new().font_family(FAMILY).font_size(16.)),
    )
    .with_key("full width");
    let mut scene = Scene::mount(
        TargetPlatform::Android,
        Align::new(Alignment::CENTER, label).into(),
        "full width",
        |region| region,
    );
    scene.resize(Size::new(160., 200.));
    let rect = scene.runtime.tree().element_bounds(scene.label).unwrap();
    assert_eq!(rect.origin.x, 0.);
    assert_eq!(rect.size.width, 160.);

    scene.pointer(PointerPhase::Down, 5);
    scene.frame(500);
    scene.pointer(PointerPhase::Up, 5);
    scene.settle();
    assert_eq!(scene.selection(), TextSelection::new(0, 10));
    let state = scene.handles();
    let handles = state
        .handles()
        .expect("both selection handles are attached");
    let y = rect.origin.y + rect.size.height;
    assert_eq!(handles.start.anchor, Offset::new(0., y));
    assert_eq!(handles.end.unwrap().anchor, Offset::new(160., y));
    assert!(scene.visible("start") && scene.visible("end"));
    assert_eq!(state.individual_handle_opacities(), Some((1., Some(1.))));
}

#[test]
fn selectable_handles_attach_to_the_projected_word_edges() {
    assert_selectable_handles_follow_camera(true);
}

#[test]
fn selectable_handles_follow_the_camera_without_a_toolbar_builder() {
    assert_selectable_handles_follow_camera(false);
}

fn assert_selectable_handles_follow_camera(toolbar: bool) {
    use std::cell::Cell;

    use incular_core::Matrix4;
    use incular_widgets::Transform;

    const FAMILY: &str = "Pinned projective handle Ahem";
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH") else {
        return;
    };
    incular_text::register_application_font_as(FAMILY, std::fs::read(path).unwrap());
    let label = Widget::from(
        Text::new("abcdefghij").style(TextStyle::new().font_family(FAMILY).font_size(14.)),
    )
    .with_key("projective word");
    let perspective = Rc::new(Cell::new(0.01));
    let revision = Rc::new(Cell::new(0));
    let transformed = Widget::stateful_builder(revision.clone(), {
        let perspective = perspective.clone();
        move |_| {
            let mut matrix = *Matrix4::IDENTITY.columns();
            matrix[7] = perspective.get();
            Transform::from_matrix4(Matrix4::from_columns(matrix), label.clone())
                .unwrap()
                .into()
        }
    });
    let mut scene = Scene::mount_configured_with_toolbar(
        TargetPlatform::Android,
        Align::new(Alignment::TOP_LEFT, transformed).into(),
        "projective word",
        |region| region,
        |region| {
            region.selection_handle_builder(|_, handle| {
                let key = match handle.handle_type {
                    SelectionHandleType::Left => "start",
                    SelectionHandleType::Right => "end",
                    SelectionHandleType::Collapsed => "collapsed",
                };
                Widget::from(
                    Positioned::new(SizedBox::square(20.))
                        .left(handle.anchor.x)
                        .top(handle.anchor.y),
                )
                .with_key(key)
            })
        },
        toolbar,
    );
    let point = Offset::new(70. / 1.07, 7. / 1.07);
    scene.pointer_at(PointerPhase::Down, point);
    scene.frame(500);
    scene.pointer_at(PointerPhase::Up, point);
    scene.settle();
    assert_eq!(scene.selection(), TextSelection::new(0, 10));
    let first_markers =
        ["start", "end"].map(|key| scene.runtime.tree().element_with_key(&key.into()).unwrap());
    for (step, coefficient) in [0.01, 0., -0.01, 0.01].into_iter().enumerate() {
        if step != 0 {
            perspective.set(coefficient);
            revision.set(step as u64);
            scene.frame(16);
        }
        assert_eq!(scene.selection(), TextSelection::new(0, 10));
        let handles = scene.handles().handles().expect("mounted handles");
        let divisor = 1. + 14. * coefficient as f32;
        for (index, (key, handle, wanted)) in [
            ("start", handles.start, Offset::new(0., 14. / divisor)),
            (
                "end",
                handles.end.unwrap(),
                Offset::new(140. / divisor, 14. / divisor),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(
                (handle.anchor.x - wanted.x).abs() < 0.001,
                "{coefficient}: {handle:?}"
            );
            assert!(
                (handle.anchor.y - wanted.y).abs() < 0.001,
                "{coefficient}: {handle:?}"
            );
            let tree = scene.runtime.tree();
            let element = tree.element_with_key(&key.into()).unwrap();
            assert_eq!(element, first_markers[index]);
            let painted = tree.element_bounds(element).unwrap().origin;
            assert!(
                (painted.x - wanted.x).abs() < 0.001,
                "{coefficient} {key}: {painted:?}"
            );
            assert!(
                (painted.y - wanted.y).abs() < 0.001,
                "{coefficient} {key}: {painted:?}"
            );
        }
    }
}

#[test]
fn configuring_the_toolbar_does_not_replace_the_selected_paragraph_or_handles() {
    use std::cell::Cell;

    use incular_runtime::TextShortcutPlatform;

    let enabled = Rc::new(Cell::new(false));
    let revision = Rc::new(Cell::new(0));
    let selection = SelectionAreaController::new();
    let scene = Widget::stateful_builder(revision.clone(), {
        let enabled = enabled.clone();
        let selection = selection.clone();
        move |_| {
            let text = Widget::from(Text::new("A selectable line")).with_key("retained paragraph");
            let region = SelectableRegion::new(text)
                .controller(selection.clone())
                .selection_handle_builder(|_, handle| {
                    let key = match handle.handle_type {
                        SelectionHandleType::Left => "retained left",
                        SelectionHandleType::Right => "retained right",
                        SelectionHandleType::Collapsed => "retained collapsed",
                    };
                    Widget::from(
                        Positioned::new(SizedBox::square(10.))
                            .left(handle.anchor.x)
                            .top(handle.anchor.y),
                    )
                    .with_key(key)
                });
            if enabled.get() {
                region
                    .context_menu_builder(|_, _| {
                        Widget::from(SizedBox::square(10.)).with_key("optional region toolbar")
                    })
                    .into()
            } else {
                region.into()
            }
        }
    });
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, scene).into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    let view = Constraints::tight(Size::new(400., 200.));
    let now = Instant::now();
    let frame = |runtime: &mut Runtime, n: u64| {
        runtime
            .run_frame_at(view, now + Duration::from_millis(160 * n))
            .unwrap();
    };
    let node = |runtime: &Runtime, name: &str| runtime.tree().element_with_key(&name.into());
    frame(&mut runtime, 0);
    let paragraph = node(&runtime, "retained paragraph").unwrap();
    let region = runtime
        .tree()
        .selectable_keyboard_region(paragraph)
        .unwrap();
    assert!(runtime.select_all_from_selectable_region_toolbar(region));
    frame(&mut runtime, 1);
    let markers = ["retained left", "retained right"];
    let first = markers.map(|key| node(&runtime, key).unwrap());
    assert_eq!(selection.selected_text(), "A selectable line");

    enabled.set(true);
    revision.set(1);
    frame(&mut runtime, 2);
    assert!(
        runtime
            .tree()
            .selectable_text_context_menu(region)
            .is_some()
    );
    assert!(node(&runtime, "optional region toolbar").is_none());
    assert!(runtime.select_all_from_selectable_region_toolbar(region));
    frame(&mut runtime, 3);
    assert!(node(&runtime, "optional region toolbar").is_some());
    assert_eq!(markers.map(|key| node(&runtime, key).unwrap()), first);

    enabled.set(false);
    revision.set(2);
    frame(&mut runtime, 4);
    assert!(
        runtime
            .tree()
            .selectable_text_context_menu(region)
            .is_none()
    );
    assert!(node(&runtime, "optional region toolbar").is_none());
    assert_eq!(node(&runtime, "retained paragraph"), Some(paragraph));
    assert_eq!(markers.map(|key| node(&runtime, key).unwrap()), first);
    assert_eq!(selection.selected_text(), "A selectable line");
}

#[test]
fn ordinary_text_admits_two_genuine_touch_grips_on_android_but_serializes_ios() {
    for platform in [TargetPlatform::Android, TargetPlatform::Ios] {
        let text = Widget::from(
            Text::new("How are you?")
                .style(TextStyle::new().font_family("monospace").font_size(48.)),
        )
        .with_key("text");
        let mut scene = Scene::mount(platform, text, "text", |region| region);
        start_word_selection(&mut scene, 6);
        assert_eq!(scene.selection(), TextSelection::new(4, 7));
        let handles = scene.handles().handles().unwrap();
        let start = handles.start.anchor + Offset::new(-4., 4.);
        let end = handles.end.unwrap().anchor + Offset::new(4., 4.);
        let previous = scene.position(scene.label, 3, true) - scene.position(scene.label, 4, true);
        // Use equal spatial steps across the two glyphs, as with the
        // reference's fixed-width font. This fallback font has unequal advances.
        let next = Offset::new(
            (scene.position(scene.label, 9, true).x - scene.position(scene.label, 7, true).x) * 0.5,
            0.,
        );
        let further = next;
        let send = |scene: &mut Scene, pointer, phase, position| {
            scene.runtime.handle_input_at(
                InputEvent::PointerWithMetadata {
                    pointer,
                    device: 1,
                    kind: PointerDeviceKind::Touch,
                    phase,
                    position,
                    buttons: if phase == PointerPhase::Up {
                        0
                    } else {
                        PRIMARY_POINTER_BUTTON
                    },
                    button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                    sample: Default::default(),
                },
                scene.time,
            );
        };

        send(&mut scene, 11, PointerPhase::Down, start);
        scene.frame(16);
        send(&mut scene, 11, PointerPhase::Move, start + previous);
        assert_eq!(scene.selection(), TextSelection::new(3, 7), "{platform:?}");
        send(&mut scene, 12, PointerPhase::Down, end);
        scene.frame(16);
        send(&mut scene, 12, PointerPhase::Move, end + next);
        let parallel = platform == TargetPlatform::Android;
        assert_eq!(
            scene.selection(),
            TextSelection::new(3, if parallel { 8 } else { 7 }),
            "{platform:?}"
        );
        send(&mut scene, 11, PointerPhase::Up, start + previous);
        scene.frame(16);
        send(&mut scene, 12, PointerPhase::Move, end + next + further);
        assert_eq!(
            scene.selection(),
            TextSelection::new(3, if parallel { 9 } else { 8 }),
            "{platform:?}"
        );
        send(&mut scene, 12, PointerPhase::Up, end + next + further);
    }
}

#[test]
fn the_ordinary_handle_accepts_unknown_but_not_an_inverted_stylus() {
    for kind in [
        PointerDeviceKind::Unknown,
        PointerDeviceKind::InvertedStylus,
    ] {
        let text = Widget::from(
            Text::new("How are you?")
                .style(TextStyle::new().font_family("monospace").font_size(48.)),
        )
        .with_key("text");
        let mut scene = Scene::mount_configured(
            TargetPlatform::Android,
            Align::new(Alignment::TOP_LEFT, text).into(),
            "text",
            |region| region,
            |region| {
                region.selection_handle_builder(|_, handle| {
                    let rect = handle.rect();
                    Positioned::new(Widget::box_(
                        rect.size,
                        incular_core::Color::rgba(11, 23, 37, 255),
                    ))
                    .left(rect.origin.x)
                    .top(rect.origin.y)
                    .into()
                })
            },
        );
        start_word_selection(&mut scene, 6);
        assert_eq!(scene.selection(), TextSelection::new(4, 7));
        let effects = Rc::new(RefCell::new(Vec::new()));
        let record = effects.clone();
        scene
            .runtime
            .set_haptic_feedback_handler(Some(Rc::new(move |effect| {
                record.borrow_mut().push(effect);
            })));
        let start = scene.handles().handles().unwrap().start.anchor + Offset::new(-2., 5.);
        let delta = scene.position(scene.label, 3, true) - scene.position(scene.label, 4, true);
        scene.pointer_kind_at(PointerPhase::Down, start, kind);
        scene.frame(16);
        scene.pointer_kind_at(PointerPhase::Move, start + delta, kind);
        scene.pointer_kind_at(PointerPhase::Up, start + delta, kind);
        scene.frame(16);
        let expected_start = if kind == PointerDeviceKind::Unknown {
            3
        } else {
            4
        };
        assert_eq!(
            scene.selection(),
            TextSelection::new(expected_start, 7),
            "{kind:?}"
        );
        assert!(effects.borrow().is_empty(), "{kind:?}");
    }
}
