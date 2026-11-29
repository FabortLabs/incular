//! Real retained RawScrollbar input using the pinned Flutter geometry.
use std::time::{Duration, Instant};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Rect, Size,
};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_widgets::{
    Directionality, RawScrollbar, RawScrollbarStyle, ScrollBehavior, ScrollConfiguration,
    SingleChildScrollView, Widget,
};

const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};
const INK: Color = Color::rgba(188, 188, 188, 102);

struct Scene {
    runtime: Runtime,
    controller: ScrollController,
    at: Instant,
}

impl Scene {
    fn new(content: f32, always_visible: bool) -> Self {
        let controller = ScrollController::new();
        let view =
            SingleChildScrollView::new(Widget::box_(Size::new(content, content), Color::WHITE))
                .controller(controller.clone());
        let mut scrollbar = RawScrollbar::new(controller.clone());
        scrollbar.set_style(RawScrollbarStyle {
            thumb_visibility: Some(always_visible),
            ..RawScrollbarStyle::default()
        });
        // An explicit overlay must work even when there is no automatic
        // desktop scrollbar underneath it.
        let widget = ScrollConfiguration::new(scrollbar.with_child(view))
            .behavior(ScrollBehavior::new().scrollbars(false));
        let runtime = Runtime::new(Directionality::new(TextDirection::Ltr, widget).into()).unwrap();
        let mut scene = Self {
            runtime,
            controller,
            at: Instant::now(),
        };
        scene.frame(0);
        scene
    }

    fn frame(&mut self, ms: u64) -> DisplayList {
        self.runtime
            .run_frame_at(
                Constraints::tight(SIZE),
                self.at + Duration::from_millis(ms),
            )
            .unwrap()
            .0
    }

    fn pointer(&mut self, ms: u64, phase: PointerPhase, kind: PointerDeviceKind, x: f32, y: f32) {
        let contact = kind == PointerDeviceKind::Touch;
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: if contact { 2 } else { 1 },
                phase,
                position: Offset::new(x, y),
                kind,
                buttons: u32::from(
                    contact && matches!(phase, PointerPhase::Down | PointerPhase::Move),
                ),
                button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                    .then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
            },
            self.at + Duration::from_millis(ms),
        );
    }

    fn touch(&mut self, ms: u64, phase: PointerPhase, y: f32) {
        self.pointer(ms, phase, PointerDeviceKind::Touch, 797., y);
    }
}

fn thumb(list: &DisplayList) -> Option<Rect> {
    list.commands()
        .iter()
        .rev()
        .find_map(|command| match command {
            PaintCommand::Rect { rect, color } if *color == INK => Some(*rect),
            _ => None,
        })
}

fn rect(top: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(794., top), Size::new(6., height))
}

#[test]
fn the_retained_thumb_captures_touch_and_moves_ten_pixels() {
    let mut scene = Scene::new(4000., true);
    assert_eq!(thumb(&scene.frame(300)), Some(rect(0., 90.)));
    assert_eq!(scene.controller.offset(), 0.);
    scene.touch(310, PointerPhase::Down, 45.);
    scene.touch(340, PointerPhase::Move, 55.);
    scene.touch(370, PointerPhase::Up, 55.);
    assert!(scene.controller.offset() > 20.);
    assert_eq!(thumb(&scene.frame(400)), Some(rect(10., 90.)));
    assert!(scene.controller.current_activity_id().is_none());
}

#[test]
fn clicking_either_side_of_the_thumb_pages_on_release() {
    let mut scene = Scene::new(1000., true);
    assert_eq!(thumb(&scene.frame(300)), Some(rect(0., 360.)));
    scene.touch(310, PointerPhase::Down, 550.);
    assert_eq!(
        scene.controller.offset(),
        0.,
        "down has not committed the tap"
    );
    scene.touch(330, PointerPhase::Up, 550.);
    scene.frame(330);
    scene.frame(380);
    assert!((scene.controller.offset() - 200.).abs() < 0.01);
    assert_eq!(thumb(&scene.frame(450)), Some(rect(240., 360.)));
    assert_eq!(scene.controller.offset(), 400.);
    scene.touch(600, PointerPhase::Down, 50.);
    scene.touch(620, PointerPhase::Up, 50.);
    scene.frame(620);
    assert_eq!(thumb(&scene.frame(750)), Some(rect(0., 360.)));
    assert_eq!(scene.controller.offset(), 0.);
}

#[test]
fn a_mouse_can_reveal_the_thumb_before_any_scroll_updates() {
    let mut scene = Scene::new(4000., false);
    assert_eq!(thumb(&scene.frame(300)), None);
    scene.pointer(310, PointerPhase::Move, PointerDeviceKind::Mouse, 794., 5.);
    scene.frame(310);
    assert_eq!(thumb(&scene.frame(620)), Some(rect(0., 90.)));
    assert_eq!(scene.controller.offset(), 0.);
}

#[test]
fn a_track_page_moves_by_eighty_percent_of_the_viewport_and_rejects_canceled_taps() {
    let mut scene = Scene::new(4000., true);
    scene.frame(300);
    scene.touch(310, PointerPhase::Down, 500.);
    scene.touch(320, PointerPhase::Move, 540.);
    scene.touch(330, PointerPhase::Up, 540.);
    scene.frame(450);
    assert_eq!(scene.controller.offset(), 0.);

    scene.touch(500, PointerPhase::Down, 500.);
    scene.touch(510, PointerPhase::Cancel, 500.);
    scene.frame(650);
    assert_eq!(scene.controller.offset(), 0.);

    scene.touch(660, PointerPhase::Down, 500.);
    scene.touch(670, PointerPhase::Up, 500.);
    scene.frame(670);
    scene.frame(790);
    assert!((scene.controller.offset() - 480.).abs() < 0.01);
}

#[test]
fn a_held_track_press_pages_once_before_release() {
    let mut scene = Scene::new(4000., true);
    scene.frame(300);
    scene.touch(310, PointerPhase::Down, 500.);
    scene.frame(409);
    assert_eq!(scene.controller.offset(), 0.);
    scene.frame(410);
    scene.frame(460);
    assert!((230. ..=255.).contains(&scene.controller.offset()));
    scene.frame(520);
    assert_eq!(scene.controller.offset(), 480.);
    scene.touch(530, PointerPhase::Up, 500.);
    scene.frame(530);
    scene.frame(650);
    assert_eq!(scene.controller.offset(), 480.);
}

fn scene_with_thumb_minima(content: f32, minimum: f32, overscroll: Option<f32>) -> Scene {
    use incular_scroll::ScrollPhysics;
    let controller = ScrollController::new();
    let view = SingleChildScrollView::new(Widget::box_(Size::new(1000., content), Color::WHITE))
        .controller(controller.clone())
        .physics(ScrollPhysics::default().bouncing());
    let bar = RawScrollbar::new(controller.clone()).thumb_visibility(true);
    let bar = match overscroll {
        Some(floor) => bar.min_lengths(minimum, Some(floor)),
        None => bar.min_thumb_length(minimum),
    };
    let scene = ScrollConfiguration::new(bar.with_child(view))
        .behavior(ScrollBehavior::new().scrollbars(false));
    let mut scene = Scene {
        runtime: Runtime::new(Directionality::new(TextDirection::Ltr, scene).into()).unwrap(),
        controller,
        at: Instant::now(),
    };
    scene.frame(0);
    scene
}

#[test]
fn a_mounted_raw_scrollbar_uses_the_explicit_normal_thumb_minimum() {
    let mut scene = scene_with_thumb_minima(50_000., 21., Some(8.));
    assert_eq!(thumb(&scene.frame(300)), Some(rect(0., 21.)));
}

#[test]
fn a_real_overscroll_drag_uses_an_inherited_or_explicit_thumb_floor() {
    for (content, floor) in [(10_000., Some(8.)), (50_000., None)] {
        let mut scene = scene_with_thumb_minima(content, 36., floor);
        let _ = scene.frame(300);
        scene.pointer(
            310,
            PointerPhase::Down,
            PointerDeviceKind::Touch,
            400.,
            300.,
        );
        scene.pointer(
            330,
            PointerPhase::Move,
            PointerDeviceKind::Touch,
            400.,
            1300.,
        );
        let list = scene.frame(350);
        assert!(scene.controller.offset() < 0.);
        assert_eq!(thumb(&list), Some(rect(0., floor.unwrap_or(36.))));
        scene.pointer(360, PointerPhase::Up, PointerDeviceKind::Touch, 400., 1300.);
    }
}

fn fading_thumb(list: &DisplayList) -> Option<(Rect, u8)> {
    list.commands()
        .iter()
        .rev()
        .find_map(|command| match command {
            PaintCommand::Rect { rect, color }
                if (color.red, color.green, color.blue) == (188, 188, 188) =>
            {
                Some((*rect, color.alpha))
            }
            _ => None,
        })
}

fn drag_the_viewport(scene: &mut Scene) {
    scene.pointer(10, PointerPhase::Down, PointerDeviceKind::Touch, 400., 300.);
    scene.pointer(40, PointerPhase::Move, PointerDeviceKind::Touch, 400., 280.);
    scene.frame(40);
    assert_eq!(fading_thumb(&scene.frame(540)), Some((rect(3., 90.), 102)));
}

#[test]
fn a_held_content_drag_stays_opaque_then_fades_at_the_exact_release_delay() {
    let mut scene = Scene::new(4000., false);
    drag_the_viewport(&mut scene);
    assert_eq!(fading_thumb(&scene.frame(3540)), Some((rect(3., 90.), 102)));
    assert_eq!(fading_thumb(&scene.frame(6540)), Some((rect(3., 90.), 102)));

    scene.pointer(6540, PointerPhase::Up, PointerDeviceKind::Touch, 400., 280.);
    scene.frame(6540);
    assert_eq!(fading_thumb(&scene.frame(7140)), Some((rect(3., 90.), 102)));
    assert_eq!(fading_thumb(&scene.frame(7290)), Some((rect(3., 90.), 79)));
    assert_eq!(fading_thumb(&scene.frame(7440)), None);
}

#[test]
fn reentering_the_track_reverses_an_in_progress_fade_without_moving_the_thumb() {
    let mut scene = Scene::new(4000., false);
    drag_the_viewport(&mut scene);
    scene.pointer(540, PointerPhase::Up, PointerDeviceKind::Touch, 400., 280.);
    scene.frame(540);
    scene.frame(1140);
    assert_eq!(fading_thumb(&scene.frame(1290)), Some((rect(3., 90.), 79)));

    scene.pointer(1290, PointerPhase::Move, PointerDeviceKind::Mouse, 794., 5.);
    assert_eq!(fading_thumb(&scene.frame(1290)), Some((rect(3., 90.), 79)));
    assert_eq!(fading_thumb(&scene.frame(1440)), Some((rect(3., 90.), 102)));
    assert_eq!(fading_thumb(&scene.frame(3540)), Some((rect(3., 90.), 102)));
}

#[test]
fn another_hover_event_in_the_same_scrollbar_cancels_a_restarted_timer() {
    let mut scene = Scene::new(4000., false);
    scene.pointer(10, PointerPhase::Move, PointerDeviceKind::Mouse, 795., 5.);
    scene.frame(10);
    assert_eq!(fading_thumb(&scene.frame(310)), Some((rect(0., 90.), 102)));

    // A scroll update/end arms a new fade timer. An actual subsequent hover
    // in the same hit region is still supposed to cancel that timer.
    scene.controller.jump_to(20.);
    assert_eq!(fading_thumb(&scene.frame(400)), Some((rect(3., 90.), 102)));
    scene.pointer(690, PointerPhase::Move, PointerDeviceKind::Mouse, 796., 6.);
    scene.frame(690);
    assert_eq!(fading_thumb(&scene.frame(2000)), Some((rect(3., 90.), 102)));

    scene.pointer(2100, PointerPhase::Move, PointerDeviceKind::Mouse, 750., 5.);
    scene.frame(2100);
    assert_eq!(fading_thumb(&scene.frame(2699)), Some((rect(3., 90.), 102)));
    assert_eq!(fading_thumb(&scene.frame(2850)), Some((rect(3., 90.), 79)));
    assert_eq!(fading_thumb(&scene.frame(3000)), None);
}

fn scroll_position_scene(
    controller: ScrollController,
    child: impl Into<Widget>,
    platform: incular_config::TargetPlatform,
) -> Scene {
    let bar = RawScrollbar::new(controller.clone())
        .thumb_visibility(true)
        .with_child(child);
    let view = Directionality::new(
        TextDirection::Ltr,
        ScrollConfiguration::new(bar)
            .behavior(ScrollBehavior::new().platform(platform).scrollbars(false)),
    );
    let mut scene = Scene {
        runtime: Runtime::new(view.into()).unwrap(),
        controller,
        at: Instant::now(),
    };
    scene.frame(0);
    scene
}

fn centered_view(count: usize, platform: incular_config::TargetPlatform) -> Scene {
    use incular_widgets::{CustomScrollView, Sliver, SliverToBoxAdapter};

    let controller = ScrollController::new();
    let slivers = (0..count).map(|_| {
        Box::new(SliverToBoxAdapter::new(Widget::box_(
            Size::new(800., 600.),
            Color::WHITE,
        ))) as Box<dyn Sliver>
    });
    let view = CustomScrollView::new(slivers)
        .center(1)
        .controller(controller.clone());
    scroll_position_scene(controller, view, platform)
}

#[test]
fn a_centered_view_scrolls_negative_without_making_its_thumb_jump() {
    use incular_config::TargetPlatform::*;

    for platform in [Linux, MacOs, Windows, Android, Ios, Fuchsia] {
        let mut scene = centered_view(3, platform);
        assert_eq!(
            (scene.controller.min_offset(), scene.controller.max_offset()),
            (-600., 600.)
        );
        assert_eq!(scene.controller.offset(), 0.);
        assert_eq!(thumb(&scene.frame(300)), Some(rect(200., 200.)));

        scene.touch(310, PointerPhase::Down, 300.);
        scene.touch(340, PointerPhase::Move, 290.);
        scene.touch(370, PointerPhase::Up, 290.);
        assert!(scene.controller.offset() < -20.);
        assert_eq!(thumb(&scene.frame(400)), Some(rect(190., 200.)));
    }
}

#[test]
fn a_centered_view_with_only_negative_scroll_is_still_scrollable() {
    let mut scene = centered_view(2, incular_config::TargetPlatform::Linux);
    assert_eq!(
        (scene.controller.min_offset(), scene.controller.max_offset()),
        (-600., 0.)
    );
    assert_eq!(thumb(&scene.frame(300)), Some(rect(300., 300.)));
    scene.touch(310, PointerPhase::Down, 450.);
    scene.touch(340, PointerPhase::Move, 440.);
    scene.touch(370, PointerPhase::Up, 440.);
    assert!((scene.controller.offset() + 20.).abs() < 0.001);
    assert_eq!(thumb(&scene.frame(400)), Some(rect(290., 300.)));
}

#[test]
fn dragging_a_reversed_thumb_up_increases_the_logical_offset() {
    let controller = ScrollController::new();
    let view = SingleChildScrollView::new(Widget::box_(Size::new(4000., 4000.), Color::WHITE))
        .controller(controller.clone())
        .reverse(true);
    let mut scene =
        scroll_position_scene(controller, view, incular_config::TargetPlatform::Android);
    assert_eq!(scene.controller.offset(), 0.);
    assert_eq!(thumb(&scene.frame(300)), Some(rect(510., 90.)));
    scene.touch(310, PointerPhase::Down, 550.);
    scene.touch(340, PointerPhase::Move, 540.);
    scene.touch(370, PointerPhase::Up, 540.);
    assert!(scene.controller.offset() > 20.);
    assert_eq!(thumb(&scene.frame(400)), Some(rect(500., 90.)));
}

fn with_thumb_drag_platform(
    platform: incular_config::TargetPlatform,
    physics: incular_scroll::ScrollPhysics,
) -> Scene {
    let controller = ScrollController::new();
    let scroll_view =
        SingleChildScrollView::new(Widget::box_(Size::new(4000., 4000.), Color::WHITE))
            .controller(controller.clone());
    let bar = RawScrollbar::new(controller.clone()).thumb_visibility(true);
    let configuration = ScrollConfiguration::new(bar.with_child(scroll_view)).behavior(
        ScrollBehavior::new()
            .platform(platform)
            .physics(physics)
            .scrollbars(false),
    );
    let mut scene = Scene {
        runtime: Runtime::new(Directionality::new(TextDirection::Ltr, configuration).into())
            .unwrap(),
        controller,
        at: Instant::now(),
    };
    scene.frame(0);
    scene
}

fn try_negative_thumb_offset(scene: &mut Scene) -> DisplayList {
    assert_eq!(scene.controller.offset(), 0.);
    assert_eq!(thumb(&scene.frame(300)), Some(rect(0., 90.)));
    scene.touch(310, PointerPhase::Down, 45.);
    scene.frame(580);
    scene.touch(600, PointerPhase::Move, 35.);
    scene.frame(620)
}

#[test]
fn the_scrollbars_mobile_policy_cannot_override_clamping_scroll_physics() {
    use incular_config::TargetPlatform;
    use incular_scroll::ScrollPhysics;

    for platform in [TargetPlatform::Linux, TargetPlatform::Ios] {
        let mut scene = with_thumb_drag_platform(platform, ScrollPhysics::clamping());
        let pixels = try_negative_thumb_offset(&mut scene);
        assert_eq!(scene.controller.offset(), 0.);
        assert_eq!(thumb(&pixels), Some(rect(0., 90.)));
        scene.touch(660, PointerPhase::Up, 35.);
    }
}

#[test]
fn desktop_and_fuchsia_thumb_drags_clamp_even_when_viewport_physics_can_bounce() {
    use incular_config::TargetPlatform;
    use incular_scroll::ScrollPhysics;

    for platform in [
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
        TargetPlatform::Fuchsia,
    ] {
        let mut scene =
            with_thumb_drag_platform(platform, ScrollPhysics::BOUNCING.always_scrollable());
        let pixels = try_negative_thumb_offset(&mut scene);
        assert_eq!(scene.controller.offset(), 0.);
        assert_eq!(thumb(&pixels), Some(rect(0., 90.)));
        scene.touch(660, PointerPhase::Up, 35.);
    }
}

#[test]
fn android_and_ios_thumb_drags_can_bounce_and_shrink_the_thumb_until_release() {
    use incular_config::TargetPlatform;
    use incular_scroll::ScrollPhysics;

    for platform in [TargetPlatform::Android, TargetPlatform::Ios] {
        let mut scene =
            with_thumb_drag_platform(platform, ScrollPhysics::BOUNCING.always_scrollable());
        let pixels = try_negative_thumb_offset(&mut scene);
        assert!(
            scene.controller.offset() < -66.,
            "{platform:?}: {}",
            scene.controller.offset()
        );
        let ink = thumb(&pixels).expect("the overscrolled thumb remains visible");
        assert_eq!(ink.origin, Offset::new(794., 0.));
        assert_eq!(ink.size.width, 6.);
        assert!((ink.size.height - 80.).abs() < 0.0001, "{platform:?}: {ink:?}");
        scene.touch(660, PointerPhase::Up, 35.);
        for ms in [660, 700, 760, 840, 960, 1120, 1340, 1680] {
            scene.frame(ms);
        }
        assert!(
            scene.controller.offset().abs() < 0.1,
            "release returns from overscroll"
        );
    }
}
