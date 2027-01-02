//! Flutter 3.50.0 Scrollable's mouse-only axis configuration at runtime ingress.

use incular_config::{Axis, Constraints, TargetPlatform};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Offset, PointerDeviceKind,
    Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, ScrollBehavior, ScrollConfiguration, ScrollController,
    SizedBox, Sliver, SliverToBoxAdapter, TextDirection, Widget,
    internal::{PointerData, PointerDataChange, PointerDataSignal},
};

const PLATFORMS: [TargetPlatform; 6] = [
    TargetPlatform::Android,
    TargetPlatform::Fuchsia,
    TargetPlatform::Ios,
    TargetPlatform::Linux,
    TargetPlatform::MacOs,
    TargetPlatform::Windows,
];
const POINT: Offset = Offset::new(400., 300.);
const WHEEL: Offset = Offset::new(0., 20.);

fn build(controller: &ScrollController, behavior: ScrollBehavior) -> Widget {
    let sliver: Box<dyn Sliver> = Box::new(SliverToBoxAdapter::new(SizedBox::new().width(2000.)));
    let viewport = CustomScrollView::new([sliver])
        .controller(controller.clone())
        .scroll_direction(Axis::Horizontal);
    Directionality::new(
        TextDirection::Ltr,
        ScrollConfiguration::new(viewport).behavior(behavior),
    )
    .into()
}

struct Scene {
    runtime: Runtime,
    pos: ScrollController,
}

impl Scene {
    fn new(behavior: ScrollBehavior) -> Self {
        let pos = ScrollController::new();
        let mut scene = Self {
            runtime: Runtime::new(build(&pos, behavior)).unwrap(),
            pos,
        };
        scene.frame();
        scene
    }

    fn frame(&mut self) {
        self.runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
    }

    fn input(&mut self) {
        let _ = self.runtime.handle_input(InputEvent::ScrollAt {
            position: POINT,
            delta: WHEEL,
        });
    }

    fn packet(&mut self, kind: PointerDeviceKind, delta: Offset) {
        self.runtime.handle_pointer_data_packet(
            1,
            1.,
            [PointerData {
                view_id: 1,
                pointer: 7,
                device: 5,
                kind,
                physical_position: POINT,
                signal: PointerDataSignal::Scroll(delta),
                ..PointerData::new(PointerDataChange::Hover, Instant::now())
            }],
        );
    }

    fn key(&mut self, down: bool, key: KeyboardKey, code: Code, modifiers: Modifiers) {
        let mut event = if down {
            KeyboardEvent::key_down(key, code)
        } else {
            KeyboardEvent::key_up(key, code)
        };
        event.modifiers = modifiers;
        let _ = self.runtime.handle_input(InputEvent::Key(event));
    }

    fn shift(&mut self, down: bool, code: Code) {
        self.key(
            down,
            KeyboardKey::Named(NamedKey::Shift),
            code,
            if down {
                Modifiers::SHIFT
            } else {
                Modifiers::empty()
            },
        );
    }

    fn alt_left(&mut self, down: bool) {
        self.key(
            down,
            KeyboardKey::Named(NamedKey::Alt),
            Code::AltLeft,
            if down {
                Modifiers::ALT
            } else {
                Modifiers::empty()
            },
        );
    }
}

#[test]
fn either_default_shift_key_swaps_desktop_mouse_axes_on_all_platforms() {
    for platform in PLATFORMS {
        for shift in [Code::ShiftLeft, Code::ShiftRight] {
            let mut scene = Scene::new(ScrollBehavior::new().platform(platform));
            scene.input();
            assert_eq!(scene.pos.offset(), 0., "{platform:?}");
            scene.shift(true, shift);
            scene.input();
            assert_eq!(scene.pos.offset(), 20., "{platform:?}");
            scene.shift(false, shift);
            scene.frame();
            scene.input();
            assert_eq!(scene.pos.offset(), 20., "{platform:?}");
        }
    }
}

#[test]
fn a_trackpad_uses_literal_axes_even_while_shift_is_held_on_all_platforms() {
    for platform in PLATFORMS {
        let mut scene = Scene::new(ScrollBehavior::new().platform(platform));
        scene.packet(PointerDeviceKind::Trackpad, WHEEL);
        assert_eq!(scene.pos.offset(), 0., "{platform:?}");
        scene.shift(true, Code::ShiftLeft);
        scene.packet(PointerDeviceKind::Trackpad, WHEEL);
        assert_eq!(scene.pos.offset(), 0., "{platform:?}");
        scene.shift(false, Code::ShiftLeft);
        scene.frame();
        scene.packet(PointerDeviceKind::Trackpad, WHEEL);
        assert_eq!(scene.pos.offset(), 0., "{platform:?}");
        scene.packet(PointerDeviceKind::Trackpad, Offset::new(20., 0.));
        assert_eq!(
            scene.pos.offset(),
            20.,
            "positive trackpad control: {platform:?}"
        );
    }
}

#[test]
fn custom_left_alt_replaces_shift_on_all_platforms() {
    for platform in PLATFORMS {
        let mut scene = Scene::new(
            ScrollBehavior::new()
                .platform(platform)
                .pointer_axis_modifiers([Code::AltLeft.into()]),
        );
        scene.packet(PointerDeviceKind::Mouse, WHEEL);
        assert_eq!(scene.pos.offset(), 0., "{platform:?}");
        scene.alt_left(true);
        scene.packet(PointerDeviceKind::Mouse, WHEEL);
        assert_eq!(scene.pos.offset(), 20., "{platform:?}");
        scene.alt_left(false);
        scene.frame();
        scene.packet(PointerDeviceKind::Mouse, WHEEL);
        assert_eq!(scene.pos.offset(), 20., "{platform:?}");
        scene.shift(true, Code::ShiftLeft);
        scene.input();
        assert_eq!(
            scene.pos.offset(),
            20.,
            "Shift should no longer flip: {platform:?}"
        );
        scene.shift(false, Code::ShiftLeft);
        scene.key(
            true,
            KeyboardKey::Named(NamedKey::Alt),
            Code::AltRight,
            Modifiers::ALT,
        );
        scene.input();
        assert_eq!(
            scene.pos.offset(),
            20.,
            "right Alt must not match: {platform:?}"
        );
    }
}

#[test]
fn a_custom_axis_modifier_remains_active_when_space_is_held_on_all_platforms() {
    for platform in PLATFORMS {
        let mut scene = Scene::new(
            ScrollBehavior::new()
                .platform(platform)
                .pointer_axis_modifiers([Code::AltLeft.into()]),
        );
        scene.input();
        assert_eq!(scene.pos.offset(), 0., "{platform:?}");
        scene.alt_left(true);
        scene.key(
            true,
            KeyboardKey::Character(" ".into()),
            Code::Space,
            Modifiers::ALT,
        );
        scene.input();
        assert_eq!(scene.pos.offset(), 20., "{platform:?}");
        scene.alt_left(false);
        scene.key(
            false,
            KeyboardKey::Character(" ".into()),
            Code::Space,
            Modifiers::empty(),
        );
        scene.frame();
        scene.input();
        assert_eq!(scene.pos.offset(), 20., "{platform:?}");
    }
}

#[test]
fn a_replaced_scroll_configuration_changes_the_existing_viewports_keys() {
    let mut scene = Scene::new(ScrollBehavior::new());
    scene.alt_left(true);
    scene.input();
    assert_eq!(scene.pos.offset(), 0.);
    let root = scene.runtime.tree().root().unwrap();
    scene
        .runtime
        .tree_mut()
        .update(
            root,
            build(
                &scene.pos,
                ScrollBehavior::new().pointer_axis_modifiers([Code::AltLeft.into()]),
            ),
        )
        .unwrap();
    scene.frame();
    scene.input();
    assert_eq!(scene.pos.offset(), 20.);
    scene
        .runtime
        .tree_mut()
        .update(
            root,
            build(&scene.pos, ScrollBehavior::new().pointer_axis_modifiers([])),
        )
        .unwrap();
    scene.frame();
    scene.input();
    assert_eq!(scene.pos.offset(), 20.);
}

#[test]
fn shared_scroll_metadata_keeps_literal_trackpad_axes_and_mouse_modifier_policy() {
    use incular_core::PointerScrollEvent;

    let send = |scene: &mut Scene, kind, delta, modifiers, scale| {
        let mut event = PointerScrollEvent::new(POINT, delta, kind);
        event.modifiers = Some(modifiers);
        event.scale = scale;
        let _ = scene.runtime.handle_input(InputEvent::PointerScroll(event));
    };
    let mut scene = Scene::new(ScrollBehavior::new());
    // A mouse wheel can report Shift directly, even before the host has
    // delivered its separate key-state event.
    send(
        &mut scene,
        PointerDeviceKind::Mouse,
        WHEEL,
        Modifiers::SHIFT,
        None,
    );
    assert_eq!(scene.pos.offset(), 20.);
    send(
        &mut scene,
        PointerDeviceKind::Trackpad,
        WHEEL,
        Modifiers::SHIFT,
        None,
    );
    assert_eq!(scene.pos.offset(), 20.);
    send(
        &mut scene,
        PointerDeviceKind::Trackpad,
        Offset::new(4.25, 5.),
        Modifiers::SHIFT,
        None,
    );
    assert_eq!(scene.pos.offset(), 24.25);
    // A pinch is not also a scroll, even when a host reports both fields.
    send(
        &mut scene,
        PointerDeviceKind::Trackpad,
        Offset::new(99., 0.),
        Modifiers::CONTROL,
        Some(1.2),
    );
    assert_eq!(scene.pos.offset(), 24.25);

    let mut custom =
        Scene::new(ScrollBehavior::new().pointer_axis_modifiers([Code::AltLeft.into()]));
    send(
        &mut custom,
        PointerDeviceKind::Mouse,
        WHEEL,
        Modifiers::SHIFT,
        None,
    );
    assert_eq!(custom.pos.offset(), 0.);
    custom.alt_left(true);
    send(
        &mut custom,
        PointerDeviceKind::Mouse,
        WHEEL,
        Modifiers::ALT,
        None,
    );
    assert_eq!(custom.pos.offset(), 20.);
    send(
        &mut custom,
        PointerDeviceKind::Trackpad,
        WHEEL,
        Modifiers::ALT,
        None,
    );
    assert_eq!(custom.pos.offset(), 20.);
}
