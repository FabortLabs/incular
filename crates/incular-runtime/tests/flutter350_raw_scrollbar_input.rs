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

    fn new_automatic() -> Self {
        let controller = ScrollController::new();
        let view = SingleChildScrollView::new(Widget::box_(Size::new(4000., 4000.), Color::WHITE))
            .controller(controller.clone());
        let widget = ScrollConfiguration::new(view)
            .behavior(ScrollBehavior::new().platform(incular_config::TargetPlatform::Linux));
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

    fn wheel(&mut self, ms: u64, x: f32, y: f32, dy: f32) {
        let _ = self.runtime.handle_input_at(
            InputEvent::ScrollAt {
                position: Offset::new(x, y),
                delta: Offset::new(0., dy),
            },
            self.at + Duration::from_millis(ms),
        );
    }
}

fn thumb(list: &DisplayList) -> Option<Rect> {
    list.expanded()
        .commands()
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
fn a_touch_at_the_trailing_thumb_edge_pages_the_track() {
    use incular_config::Axis;
    for (axis, edge, page, expected_thumb) in [
        (Axis::Vertical, 90., 480., rect(0., 90.)),
        (
            Axis::Horizontal,
            160.,
            640.,
            Rect::from_origin_size(Offset::new(0., 594.), Size::new(160., 6.)),
        ),
    ] {
        for (distance, expected) in [(edge - 0.01, 0.), (edge, page), (edge + 0.01, page)] {
            let controller = ScrollController::new();
            let view =
                SingleChildScrollView::new(Widget::box_(Size::new(4000., 4000.), Color::WHITE))
                    .controller(controller.clone())
                    .scroll_direction(axis);
            let root = ScrollConfiguration::new(
                RawScrollbar::new(controller.clone())
                    .thumb_visibility(true)
                    .with_child(view),
            )
            .behavior(ScrollBehavior::new().scrollbars(false));
            let runtime =
                Runtime::new(Directionality::new(TextDirection::Ltr, root).into()).unwrap();
            let mut scene = Scene {
                runtime,
                controller,
                at: Instant::now(),
            };
            scene.frame(0);
            assert_eq!(thumb(&scene.frame(300)), Some(expected_thumb));
            let (x, y) = match axis {
                Axis::Vertical => (797., distance),
                Axis::Horizontal => (distance, 597.),
            };
            scene.pointer(310, PointerPhase::Down, PointerDeviceKind::Touch, x, y);
            scene.pointer(330, PointerPhase::Up, PointerDeviceKind::Touch, x, y);
            scene.frame(330);
            scene.frame(450);
            assert_eq!(
                scene.controller.offset(),
                expected,
                "{axis:?} at {distance}"
            );
        }
    }
}

#[test]
fn an_automatic_thumb_uses_the_same_trailing_edge_hit_rule() {
    for (y, expected) in [(89.99, 0.), (90., 480.), (90.01, 480.)] {
        let mut scene = Scene::new_automatic();
        scene.controller.set_scrollbar_thumb_visibility(true);
        scene.frame(10);
        scene.frame(310);
        let track = scene.runtime.tree().scrollbar_diagnostics()[0];
        assert!(track.visible);
        assert_eq!(track.thumb.origin.y + track.thumb.size.height, 90.);
        let x = track.thumb.origin.x + track.thumb.size.width / 2.;
        scene.pointer(320, PointerPhase::Down, PointerDeviceKind::Touch, x, y);
        scene.frame(320);
        scene.pointer(340, PointerPhase::Up, PointerDeviceKind::Touch, x, y);
        scene.frame(460);
        assert_eq!(
            scene.controller.offset(),
            expected,
            "automatic bar at y={y}"
        );
    }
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
    list.expanded()
        .commands()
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
fn an_opaque_scrollbar_sleeps_until_the_fade_deadline() {
    let mut scene = Scene::new(4000., false);
    drag_the_viewport(&mut scene);
    scene.pointer(540, PointerPhase::Up, PointerDeviceKind::Touch, 400., 280.);
    let full = Some((rect(3., 90.), 102));
    assert_eq!(fading_thumb(&scene.frame(540)), full);
    let deadline = scene.at + Duration::from_millis(1140);
    assert_eq!(scene.runtime.next_frame_deadline(), Some(deadline));
    assert!(
        !scene.runtime.frame_requested(),
        "no animation before the timer"
    );
    assert_eq!(fading_thumb(&scene.frame(1139)), full);
    assert_eq!(scene.runtime.next_frame_deadline(), Some(deadline));
    assert!(!scene.runtime.frame_requested());

    assert_eq!(fading_thumb(&scene.frame(1140)), full);
    assert_eq!(scene.runtime.next_frame_deadline(), None);
    assert!(
        scene.runtime.frame_requested(),
        "the reverse animation is active"
    );
    assert_eq!(fading_thumb(&scene.frame(1290)), Some((rect(3., 90.), 79)));
    assert_eq!(fading_thumb(&scene.frame(1440)), None);
    assert!(!scene.runtime.frame_requested());
    assert_eq!(scene.runtime.next_frame_deadline(), None);
}

#[test]
fn an_automatic_desktop_scrollbar_also_waits_without_redrawing() {
    let mut scene = Scene::new_automatic();
    scene.pointer(10, PointerPhase::Down, PointerDeviceKind::Touch, 400., 300.);
    scene.pointer(40, PointerPhase::Move, PointerDeviceKind::Touch, 400., 280.);
    scene.frame(40);
    let painted_alpha = |frame: &DisplayList| {
        frame
            .expanded()
            .commands()
            .iter()
            .find_map(|command| match command {
                // The thumb paints at its own translated origin (794, y).
                PaintCommand::Rect { rect, color }
                    if rect.size.width == 6.
                        && (color.red, color.green, color.blue) == (188, 188, 188) =>
                {
                    Some(color.alpha)
                }
                _ => None,
            })
    };
    let full = painted_alpha(&scene.frame(540)).expect("automatic thumb");
    assert_eq!(full, 102);
    scene.pointer(540, PointerPhase::Up, PointerDeviceKind::Touch, 400., 280.);
    scene.frame(540);
    assert!(!scene.runtime.frame_requested());
    assert_eq!(
        scene.runtime.next_frame_deadline(),
        Some(scene.at + Duration::from_millis(1140))
    );
    scene.frame(1140);
    assert!(scene.runtime.frame_requested());
    let partial = painted_alpha(&scene.frame(1290)).expect("fading automatic thumb");
    assert!(partial > 0 && partial < full);
    assert_eq!(painted_alpha(&scene.frame(1440)), None);
    assert_eq!(scene.runtime.next_frame_deadline(), None);
}

#[test]
fn each_real_hover_can_cancel_the_automatic_scrollbar_deadline_in_the_same_track() {
    let mut scene = Scene::new_automatic();
    scene.pointer(10, PointerPhase::Move, PointerDeviceKind::Mouse, 795., 5.);
    scene.frame(10);
    scene.frame(310);
    assert_eq!(scene.runtime.next_frame_deadline(), None);

    scene.controller.jump_to(20.);
    scene.frame(400);
    assert_eq!(
        scene.runtime.next_frame_deadline(),
        Some(scene.at + Duration::from_millis(1000))
    );
    scene.pointer(690, PointerPhase::Move, PointerDeviceKind::Mouse, 796., 6.);
    scene.frame(690);
    assert_eq!(scene.runtime.next_frame_deadline(), None);
    assert!(!scene.runtime.frame_requested());
}

#[test]
fn an_automatic_scrollbar_honors_a_hover_queued_after_release_in_one_frame() {
    let mut scene = Scene::new_automatic();
    scene.pointer(10, PointerPhase::Down, PointerDeviceKind::Touch, 400., 300.);
    scene.pointer(40, PointerPhase::Move, PointerDeviceKind::Touch, 400., 280.);
    scene.frame(40);
    scene.frame(540);
    scene.pointer(540, PointerPhase::Up, PointerDeviceKind::Touch, 400., 280.);
    scene.pointer(540, PointerPhase::Move, PointerDeviceKind::Mouse, 795., 5.);
    scene.frame(540);
    assert_eq!(scene.runtime.next_frame_deadline(), None);
}

#[test]
fn the_top_overlapping_automatic_thumb_owns_the_drag() {
    use incular_widgets::{Stack, StackFit};

    let below = ScrollController::new();
    let above = ScrollController::new();
    let view = |controller: &ScrollController, color| {
        Widget::from(
            SingleChildScrollView::new(Widget::box_(Size::new(4000., 4000.), color))
                .controller(controller.clone()),
        )
    };
    let scene = ScrollConfiguration::new(
        Stack::new([view(&below, Color::BLACK), view(&above, Color::WHITE)]).fit(StackFit::Expand),
    )
    .behavior(ScrollBehavior::new().platform(incular_config::TargetPlatform::Linux));
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, scene).into()).unwrap();
    let start = Instant::now();
    let bounds = Constraints::tight(SIZE);
    let stamp = |ms| start + Duration::from_millis(ms);
    runtime.run_frame_at(bounds, stamp(0)).unwrap();
    below.jump_to(20.);
    above.jump_to(20.);
    runtime.run_frame_at(bounds, stamp(40)).unwrap();
    runtime.run_frame_at(bounds, stamp(340)).unwrap();
    for (ms, phase, y) in [
        (350, PointerPhase::Down, 45.),
        (380, PointerPhase::Move, 69.),
        (420, PointerPhase::Up, 69.),
    ] {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                phase,
                position: Offset::new(797., y),
                kind: PointerDeviceKind::Mouse,
                buttons: u32::from(phase != PointerPhase::Up),
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
            },
            stamp(ms),
        );
        runtime.run_frame_at(bounds, stamp(ms)).unwrap();
    }
    assert_eq!(below.offset(), 20., "background viewport stole the drag");
    assert!((above.offset() - 180.).abs() < 0.01, "{}", above.offset());
}

#[test]
fn hovering_or_removing_the_scrollbar_retires_its_wake_deadline() {
    let mut scene = Scene::new(4000., false);
    drag_the_viewport(&mut scene);
    scene.pointer(540, PointerPhase::Up, PointerDeviceKind::Touch, 400., 280.);
    scene.frame(540);
    assert!(scene.runtime.next_frame_deadline().is_some());
    scene.pointer(600, PointerPhase::Move, PointerDeviceKind::Mouse, 795., 5.);
    scene.frame(600);
    assert_eq!(scene.runtime.next_frame_deadline(), None);
    scene.pointer(620, PointerPhase::Move, PointerDeviceKind::Mouse, 750., 5.);
    scene.frame(620);
    assert_eq!(
        scene.runtime.next_frame_deadline(),
        Some(scene.at + Duration::from_millis(1220))
    );
    let root = scene.runtime.tree().root().unwrap();
    scene
        .runtime
        .schedule_update(
            root,
            Directionality::new(TextDirection::Ltr, incular_widgets::SizedBox::shrink()).into(),
        )
        .unwrap();
    scene.frame(640);
    assert_eq!(scene.runtime.next_frame_deadline(), None);
    assert!(!scene.runtime.frame_requested());
}

#[test]
fn a_late_frame_distinguishes_an_unsent_hover_from_real_hover_over_the_thumb() {
    let full = Some((rect(3., 90.), 102));
    for (mouse_x, hover_before_release) in [
        (None, false),
        (Some(790.), false),
        (Some(795.), true),
        (Some(795.), false),
    ] {
        let mut scene = Scene::new(4000., false);
        drag_the_viewport(&mut scene);
        if hover_before_release && let Some(x) = mouse_x {
            scene.pointer(540, PointerPhase::Move, PointerDeviceKind::Mouse, x, 5.);
        }
        scene.pointer(540, PointerPhase::Up, PointerDeviceKind::Touch, 400., 280.);
        if !hover_before_release && let Some(x) = mouse_x {
            scene.pointer(540, PointerPhase::Move, PointerDeviceKind::Mouse, x, 5.);
        }
        let stays_visible = mouse_x == Some(795.) && !hover_before_release;
        // Deliberately do not present at release or at the nominal deadline.
        assert_eq!(fading_thumb(&scene.frame(3540)), full);
        assert_eq!(fading_thumb(&scene.frame(3690)), full);
        assert_eq!(fading_thumb(&scene.frame(3840)), full);
        assert_eq!(fading_thumb(&scene.frame(4140)), full);
        assert_eq!(
            fading_thumb(&scene.frame(4290)),
            if stays_visible {
                full
            } else {
                Some((rect(3., 90.), 79))
            }
        );
        assert_eq!(
            fading_thumb(&scene.frame(4440)),
            if stays_visible { full } else { None }
        );
    }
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
        assert!(
            (ink.size.height - 80.).abs() < 0.0001,
            "{platform:?}: {ink:?}"
        );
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

#[test]
fn only_the_inner_thumb_paints_when_the_inner_viewport_moves() {
    use incular_widgets::{Column, SizedBox};

    let inner = ScrollController::new();
    let outer = ScrollController::new();
    let inner_ink = Color::rgba(34, 34, 34, 34);
    let outer_ink = Color::rgba(17, 17, 17, 17);
    let bar = |controller: ScrollController, ink: Color| {
        let mut bar = RawScrollbar::new(controller);
        bar.set_style(RawScrollbarStyle {
            thumb_color: ink,
            ..RawScrollbarStyle::default()
        });
        bar
    };
    let inner_widget = bar(inner.clone(), inner_ink).with_child(
        SizedBox::new().height(300.).child(
            SingleChildScrollView::new(SizedBox::new().width(800.).height(1000.))
                .controller(inner.clone()),
        ),
    );
    let outer_widget = bar(outer.clone(), outer_ink).with_child(
        SingleChildScrollView::new(
            SizedBox::new()
                .height(1000.)
                .child(Column::new([inner_widget])),
        )
        .controller(outer.clone()),
    );
    let root = Directionality::new(
        TextDirection::Ltr,
        ScrollConfiguration::new(outer_widget).behavior(ScrollBehavior::new().scrollbars(false)),
    );
    let mut scene = Scene {
        runtime: Runtime::new(root.into()).unwrap(),
        controller: outer,
        at: Instant::now(),
    };
    let before = scene.frame(0);
    let ink = |list: &DisplayList| {
        list.expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { color, .. } if color.red == 17 || color.red == 34 => {
                    Some(*color)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(ink(&before).is_empty());
    // Flutter's WidgetTester splits a 25 px drag at its 20 px drag slop.
    // The two sampled moves occur in the same instant, without a fling.
    for (phase, y) in [
        (PointerPhase::Down, 150.),
        (PointerPhase::Move, 130.),
        (PointerPhase::Move, 125.),
        (PointerPhase::Up, 125.),
    ] {
        scene.pointer(100, phase, PointerDeviceKind::Touch, 400., y);
    }
    scene.frame(100);
    let visible = scene.frame(600);
    assert_eq!(inner.offset(), 5.);
    assert_eq!(scene.controller.offset(), 0.);
    assert_eq!(ink(&visible), [inner_ink]);
}

#[test]
fn touch_can_grab_the_padded_thumb_but_the_same_mouse_drag_cannot() {
    let mut scene = Scene::new(4000., true);
    assert_eq!(thumb(&scene.frame(300)), Some(rect(0., 90.)));
    scene.pointer(310, PointerPhase::Down, PointerDeviceKind::Touch, 790., 45.);
    scene.frame(580);
    scene.pointer(600, PointerPhase::Move, PointerDeviceKind::Touch, 790., 55.);
    assert_eq!(thumb(&scene.frame(620)), Some(rect(10., 90.)));
    assert!(scene.controller.offset() > 0.);
    scene.pointer(650, PointerPhase::Move, PointerDeviceKind::Touch, 790., 45.);
    scene.pointer(675, PointerPhase::Up, PointerDeviceKind::Touch, 790., 45.);
    assert_eq!(thumb(&scene.frame(690)), Some(rect(0., 90.)));
    assert_eq!(scene.controller.offset(), 0.);

    for (ms, phase, y) in [
        (700, PointerPhase::Down, 45.),
        (725, PointerPhase::Move, 55.),
        (750, PointerPhase::Up, 55.),
    ] {
        let _ = scene.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 3,
                device: 1,
                phase,
                position: Offset::new(790., y),
                kind: PointerDeviceKind::Mouse,
                buttons: if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
            },
            scene.at + Duration::from_millis(ms),
        );
        scene.frame(ms);
    }
    assert_eq!(scene.controller.offset(), 0.);
    assert_eq!(thumb(&scene.frame(800)), Some(rect(0., 90.)));
}

#[test]
fn taps_on_the_explicit_track_or_thumb_do_not_reach_the_content() {
    use incular_widgets::{ColoredBox, GestureDetector, SizedBox};
    use std::{cell::Cell, rc::Rc};

    let controller = ScrollController::new();
    let taps = Rc::new(Cell::new(0));
    let view = SingleChildScrollView::new(
        GestureDetector::new(
            SizedBox::new()
                .width(4000.)
                .height(4000.)
                .child(ColoredBox::empty(Color::TRANSPARENT)),
        )
        .on_tap({
            let taps = taps.clone();
            move || taps.set(taps.get() + 1)
        }),
    )
    .controller(controller.clone());
    let bar = RawScrollbar::new(controller.clone())
        .thumb_visibility(true)
        .track_visibility(true);
    let mut scene = Scene {
        runtime: Runtime::new(Directionality::new(TextDirection::Ltr, bar.with_child(view)).into())
            .unwrap(),
        controller,
        at: Instant::now(),
    };
    scene.frame(0);
    assert!(thumb(&scene.frame(300)).is_some());
    let tap = |scene: &mut Scene, time, x, y| {
        scene.pointer(time, PointerPhase::Down, PointerDeviceKind::Touch, x, y);
        scene.pointer(time + 10, PointerPhase::Up, PointerDeviceKind::Touch, x, y);
        scene.frame(time + 10);
        scene.frame(time + 130);
    };
    tap(&mut scene, 310, 795., 550.);
    assert_eq!(taps.get(), 0);
    assert!(scene.controller.offset() > 0.);
    tap(&mut scene, 450, 795., 10.);
    assert_eq!(taps.get(), 0);

    scene.controller.jump_to(0.);
    assert_eq!(thumb(&scene.frame(590)), Some(rect(0., 90.)));
    tap(&mut scene, 610, 795., 10.);
    assert_eq!(taps.get(), 0);
    assert_eq!(scene.controller.offset(), 0.);
    tap(&mut scene, 750, 400., 300.);
    assert_eq!(taps.get(), 1);
}

#[test]
#[cfg(debug_assertions)]
fn an_always_visible_thumb_reports_an_unattached_controller_after_layout() {
    use incular_widgets::internal::TreeError;

    let supplied = ScrollController::new();
    let independent = ScrollController::new();
    let view = SingleChildScrollView::new(Widget::box_(Size::new(50., 1000.), Color::WHITE))
        .controller(independent.clone());
    let bar = RawScrollbar::new(supplied.clone())
        .thumb_visibility(true)
        .with_child(view);
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, bar).into()).unwrap();
    let Err(TreeError::InvalidWidgetConfiguration { widget, reason }) =
        runtime.run_frame_at(Constraints::tight(SIZE), Instant::now())
    else {
        panic!("expected the debug-frame scrollbar attachment diagnostic");
    };

    assert_eq!(widget, "RawScrollbar");
    assert!(reason.contains("The Scrollbar's ScrollController has no ScrollPosition attached."));
    assert!(independent.has_clients());
    assert!(!supplied.has_clients());
}

#[test]
fn a_position_attached_later_in_layout_and_explicit_host_metrics_are_supported() {
    use incular_widgets::{Column, SizedBox};

    let controller = ScrollController::new();
    let bar = RawScrollbar::new(controller.clone())
        .thumb_visibility(true)
        .with_child(SizedBox::new().width(800.).height(300.));
    let viewport = SizedBox::new().height(300.).child(
        SingleChildScrollView::new(Widget::box_(Size::new(800., 300.), Color::WHITE))
            .controller(controller.clone()),
    );
    let mut runtime = Runtime::new(
        Directionality::new(TextDirection::Ltr, Column::new([bar, viewport.into()])).into(),
    )
    .unwrap();

    assert!(!controller.has_clients());
    runtime
        .run_frame_at(Constraints::tight(SIZE), Instant::now())
        .unwrap();
    assert!(controller.has_clients());
    assert_eq!(
        controller.max_offset(),
        0.,
        "an attached position needs no scroll range"
    );

    let host = ScrollController::new();
    host.update_extents(1200., 600.).unwrap();
    let bar = RawScrollbar::new(host.clone())
        .thumb_visibility(true)
        .with_child(Widget::box_(SIZE, Color::WHITE));
    let mut scene = Scene {
        runtime: Runtime::new(Directionality::new(TextDirection::Ltr, bar).into()).unwrap(),
        controller: host,
        at: Instant::now(),
    };
    scene.frame(0);
    assert_eq!(thumb(&scene.frame(300)), Some(rect(0., 300.)));
    assert!(!scene.controller.has_clients());
}

#[test]
#[cfg(debug_assertions)]
fn a_detached_position_does_not_validate_an_always_visible_scrollbar() {
    use incular_widgets::internal::TreeError;

    let controller = ScrollController::new();
    let build = |attached: bool, always_visible: bool| {
        let box_ = Widget::box_(Size::new(800., 1200.), Color::WHITE);
        let bar = RawScrollbar::new(controller.clone()).thumb_visibility(always_visible);
        if attached {
            bar.with_child(SingleChildScrollView::new(box_).controller(controller.clone()))
        } else {
            bar.with_child(box_)
        }
    };
    let mut runtime = Runtime::new(build(true, true)).unwrap();
    let root = runtime.tree().root().unwrap();
    let at = Instant::now();
    let frame = |runtime: &mut Runtime, ms| {
        runtime.run_frame_at(Constraints::tight(SIZE), at + Duration::from_millis(ms))
    };

    frame(&mut runtime, 0).unwrap();
    assert!(controller.has_clients());
    runtime.schedule_update(root, build(false, false)).unwrap();
    frame(&mut runtime, 300).unwrap();
    assert!(!controller.has_clients());
    assert_eq!(
        controller.viewport_extent(),
        600.,
        "the old metrics are cached"
    );

    runtime.schedule_update(root, build(false, true)).unwrap();
    assert!(matches!(
        frame(&mut runtime, 301),
        Err(TreeError::InvalidWidgetConfiguration {
            widget: "RawScrollbar",
            ..
        })
    ));
}

#[test]
fn removing_an_always_visible_scrollbar_during_layout_skips_its_position_check() {
    use incular_widgets::{LayoutBuilder, MediaQuery, MediaQueryData};

    let controller = ScrollController::new();
    let build = |with_bar| {
        let controller = controller.clone();
        let viewport = LayoutBuilder::new(move |_, _| {
            let view =
                SingleChildScrollView::new(Widget::box_(Size::new(4000., 4000.), Color::WHITE))
                    .controller(controller.clone());
            if with_bar {
                RawScrollbar::new(controller.clone())
                    .thumb_visibility(true)
                    .with_child(view)
            } else {
                view.into()
            }
        });
        let media = MediaQueryData {
            invert_colors: with_bar,
            ..MediaQueryData::default()
        };
        Directionality::new(TextDirection::Ltr, MediaQuery::new(media, viewport)).into()
    };
    let mut runtime = Runtime::new(build(true)).unwrap();
    let root = runtime.tree().root().unwrap();
    let now = Instant::now();

    runtime.run_frame_at(Constraints::tight(SIZE), now).unwrap();
    let shown = runtime
        .run_frame_at(Constraints::tight(SIZE), now + Duration::from_millis(300))
        .unwrap()
        .0;
    assert_eq!(thumb(&shown), Some(rect(0., 90.)));
    assert!(controller.has_clients());

    runtime.schedule_update(root, build(false)).unwrap();
    let after = runtime
        .run_frame_at(Constraints::tight(SIZE), now + Duration::from_millis(301))
        .unwrap()
        .0;
    assert_eq!(thumb(&after), None);
    assert!(controller.has_clients());
    assert!(controller.jump_to(100.));
}

#[test]
fn resizing_to_an_exact_fit_removes_scrollbar_ink_and_releases_input() {
    use incular_widgets::{ColoredBox, GestureDetector, SizedBox};
    use std::{cell::Cell, rc::Rc};

    let controller = ScrollController::new();
    let taps = Rc::new(Cell::new(0));
    let build = |height, always_visible| {
        let content = SizedBox::new()
            .width(800.)
            .height(height)
            .child(ColoredBox::empty(Color::BLACK));
        let detector = GestureDetector::new(content).on_tap({
            let taps = taps.clone();
            move || taps.set(taps.get() + 1)
        });
        let view = SingleChildScrollView::new(detector).controller(controller.clone());
        RawScrollbar::new(controller.clone())
            .thumb_visibility(always_visible)
            .with_child(view)
    };
    let mut scene = Scene {
        runtime: Runtime::new(build(700., true)).unwrap(),
        controller: controller.clone(),
        at: Instant::now(),
    };
    let root = scene.runtime.tree().root().unwrap();
    scene.frame(0);
    assert!(thumb(&scene.frame(300)).is_some());
    assert_eq!(controller.max_offset(), 100.);

    scene
        .runtime
        .schedule_update(root, build(600., true))
        .unwrap();
    assert_eq!(thumb(&scene.frame(301)), None);
    assert_eq!((controller.min_offset(), controller.max_offset()), (0., 0.));
    scene.touch(310, PointerPhase::Down, 5.);
    scene.touch(320, PointerPhase::Move, 10.);
    scene.touch(330, PointerPhase::Up, 10.);
    assert_eq!(thumb(&scene.frame(350)), None);
    assert_eq!(controller.offset(), 0.);
    assert_eq!(taps.get(), 1, "the now-empty edge no longer captures input");

    scene
        .runtime
        .schedule_update(root, build(600., false))
        .unwrap();
    assert_eq!(thumb(&scene.frame(355)), None);
    scene.touch(360, PointerPhase::Down, 5.);
    scene.touch(370, PointerPhase::Up, 5.);
    scene.frame(380);
    assert_eq!(taps.get(), 2);
}

#[test]
fn enabling_an_interactive_thumb_and_replacing_its_controller_in_one_frame_is_valid() {
    use incular_widgets::{Column, Expanded, GestureDetector};
    use std::{cell::Cell, rc::Rc};

    let inactive = ScrollController::new();
    let active = ScrollController::new();
    let revision = Rc::new(Cell::new(0));
    let root = Widget::stateful_builder(revision.clone(), {
        let (inactive, active) = (inactive.clone(), active.clone());
        move |_| {
            let enabled = revision.get() != 0;
            let controller = if enabled { &active } else { &inactive };
            let button = GestureDetector::new(Widget::box_(Size::new(200., 40.), Color::BLACK))
                .on_tap({
                    let revision = revision.clone();
                    move || revision.set(1)
                });
            let view =
                SingleChildScrollView::new(Widget::box_(Size::new(100., 2000.), Color::WHITE))
                    .controller(controller.clone());
            let mut bar = RawScrollbar::new(controller.clone());
            bar.set_style(RawScrollbarStyle {
                interactive: enabled,
                thumb_visibility: Some(enabled),
                ..Default::default()
            });
            let children = [
                button.into(),
                Widget::from(Expanded::new(bar.with_child(view))),
            ];
            Directionality::new(TextDirection::Ltr, Column::new(children)).into()
        }
    });
    let mut scene = Scene {
        runtime: Runtime::new(root).unwrap(),
        controller: active.clone(),
        at: Instant::now(),
    };
    assert_eq!(thumb(&scene.frame(0)), None);
    assert!(inactive.has_clients());
    assert!(!active.has_clients());
    scene.pointer(10, PointerPhase::Down, PointerDeviceKind::Touch, 400., 20.);
    scene.pointer(20, PointerPhase::Up, PointerDeviceKind::Touch, 400., 20.);
    scene.frame(20);
    assert!(thumb(&scene.frame(320)).is_some());
    assert!(!inactive.has_clients());
    assert!(active.has_clients());
    assert_eq!(active.offset(), 0.);

    // A complete 100 px viewport drag, split at the reference test slop.
    for (phase, y) in [
        (PointerPhase::Down, 320.),
        (PointerPhase::Move, 300.),
        (PointerPhase::Move, 220.),
        (PointerPhase::Up, 220.),
    ] {
        scene.pointer(330, phase, PointerDeviceKind::Touch, 400., y);
    }
    scene.frame(330);
    assert!(active.offset() > 0.);
    assert_eq!(inactive.offset(), 0.);
}

#[test]
fn even_a_subpixel_scroll_range_remains_interactive() {
    let mut scene = Scene::new(600.125, true);
    let bar = thumb(&scene.frame(300)).expect("a positive extent paints a scrollbar");
    assert!(bar.size.height < 600.);
    assert_eq!(scene.controller.max_offset(), 0.125);
    scene.touch(310, PointerPhase::Down, 150.);
    assert!(scene.controller.current_activity_id().is_some());
    scene.touch(320, PointerPhase::Move, 150.25);
    assert_eq!(scene.controller.offset(), 0.125);
    scene.touch(330, PointerPhase::Up, 150.25);
    assert!(scene.controller.current_activity_id().is_none());
}

#[test]
fn the_mouse_wheel_scrolls_over_both_the_idle_scrollbar_and_the_content() {
    use incular_config::TargetPlatform;

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let controller = ScrollController::new();
        let widget = SingleChildScrollView::new(Widget::box_(Size::new(800., 1200.), Color::WHITE))
            .controller(controller.clone());
        let mut scene = scroll_position_scene(controller.clone(), widget, platform);
        assert_eq!(thumb(&scene.frame(300)), Some(rect(0., 300.)));
        scene.wheel(310, 798., 15., 30.);
        assert_eq!(controller.offset(), 30., "{platform:?}");
        assert_eq!(thumb(&scene.frame(310)), Some(rect(15., 300.)));
        scene.wheel(320, 198., 15., 70.);
        assert_eq!(controller.offset(), 100., "{platform:?}");
        assert_eq!(thumb(&scene.frame(320)), Some(rect(50., 300.)));
    }
}

#[test]
fn a_held_thumb_ignores_wheel_on_it_but_allows_wheel_over_content() {
    let mut scene = Scene::new(4000., true);
    assert_eq!(thumb(&scene.frame(300)), Some(rect(0., 90.)));
    scene.touch(310, PointerPhase::Down, 45.);
    scene.frame(570);
    scene.touch(580, PointerPhase::Move, 55.);
    assert_eq!(thumb(&scene.frame(580)), Some(rect(10., 90.)));
    let held = scene.controller.offset();
    assert!(held > 10.);

    scene.wheel(590, 798., 15., 20.);
    assert_eq!(
        scene.controller.offset(),
        held,
        "the native held thumb owns the edge"
    );
    assert_eq!(thumb(&scene.frame(590)), Some(rect(10., 90.)));

    scene.wheel(600, 400., 300., -90.);
    assert_eq!(
        scene.controller.offset(),
        0.,
        "wheel over the content is independent"
    );
    assert_eq!(thumb(&scene.frame(600)), Some(rect(0., 90.)));
    scene.touch(610, PointerPhase::Up, 55.);
    assert_eq!(thumb(&scene.frame(620)), Some(rect(0., 90.)));
    assert_eq!(scene.controller.offset(), 0.);
}

#[test]
fn trackpad_pan_is_safe_at_zero_range_and_scrolls_when_the_range_returns() {
    use incular_core::{PointerPanZoomEvent, PointerPanZoomPhase};

    let controller = ScrollController::new();
    let build = |height| {
        let view = SingleChildScrollView::new(Widget::box_(Size::new(100., height), Color::WHITE))
            .controller(controller.clone());
        RawScrollbar::new(controller.clone()).with_child(view)
    };
    let mut scene = Scene {
        runtime: Runtime::new(build(100.)).unwrap(),
        controller: controller.clone(),
        at: Instant::now(),
    };
    let root = scene.runtime.tree().root().unwrap();
    let fling = |scene: &mut Scene, id, time, sign: f32| {
        for (index, phase) in [
            PointerPanZoomPhase::Start,
            PointerPanZoomPhase::Update {
                pan: Offset::new(0., 20. * sign),
                scale: 1.,
                rotation: 0.,
            },
            PointerPanZoomPhase::Update {
                pan: Offset::new(0., 100. * sign),
                scale: 1.,
                rotation: 0.,
            },
            PointerPanZoomPhase::End,
        ]
        .into_iter()
        .enumerate()
        {
            let stamp = scene.at + Duration::from_millis(time + index as u64 * 40);
            let _ = scene.runtime.handle_input_at(
                InputEvent::PointerPanZoom(PointerPanZoomEvent {
                    pointer: id,
                    device: 8,
                    position: Offset::new(50., 50.),
                    phase,
                    time: stamp,
                    synthesized: false,
                }),
                stamp,
            );
        }
        scene.frame(time + 120);
        scene.frame(time + 1500)
    };
    scene.frame(0);
    assert_eq!(controller.max_offset(), 0.);
    assert_eq!(thumb(&fling(&mut scene, 22, 10, -1.)), None);
    assert_eq!(controller.offset(), 0.);
    assert_eq!(thumb(&fling(&mut scene, 23, 1515, 1.)), None);
    assert_eq!(controller.offset(), 0.);

    scene.runtime.schedule_update(root, build(700.)).unwrap();
    scene.frame(3020);
    assert_eq!(controller.max_offset(), 100.);
    assert_eq!(controller.offset(), 0.);
    fling(&mut scene, 24, 3030, -1.);
    assert_eq!(controller.offset(), 100.);
    fling(&mut scene, 25, 4540, 1.);
    assert_eq!(controller.offset(), 0.);
}

#[test]
fn growing_only_the_scroll_axis_activates_both_thumb_drag_and_track_tap() {
    use incular_config::Axis;
    use incular_widgets::GestureDetector;
    use std::{cell::Cell, rc::Rc};

    for axis in [Axis::Vertical, Axis::Horizontal] {
        let controller = ScrollController::new();
        let revision = Rc::new(Cell::new(0));
        let taps = Rc::new(Cell::new(0));
        let body = Widget::stateful_builder(revision.clone(), {
            let revision = revision.clone();
            let taps = taps.clone();
            move |_| {
                let viewport = axis.main_extent(SIZE);
                let extent = viewport + 200. * revision.get() as f32;
                GestureDetector::new(Widget::box_(
                    axis.size(extent, axis.cross_extent(SIZE)),
                    Color::WHITE,
                ))
                .on_tap({
                    let taps = taps.clone();
                    move || taps.set(taps.get() + 1)
                })
                .into()
            }
        });
        let view = SingleChildScrollView::new(body)
            .scroll_direction(axis)
            .controller(controller.clone());
        let bar = RawScrollbar::new(controller.clone()).with_child(view);
        let mut scene = Scene {
            runtime: Runtime::new(Directionality::new(TextDirection::Ltr, bar).into()).unwrap(),
            controller: controller.clone(),
            at: Instant::now(),
        };
        let on_track = |main| axis.offset(main, axis.cross_extent(SIZE) - 3.);
        let mouse = |scene: &mut Scene, ms, main| {
            let position = on_track(main);
            scene.pointer(
                ms,
                PointerPhase::Move,
                PointerDeviceKind::Mouse,
                position.x,
                position.y,
            );
        };
        let touch = |scene: &mut Scene, ms, phase, main| {
            let position = on_track(main);
            scene.pointer(ms, phase, PointerDeviceKind::Touch, position.x, position.y);
        };
        scene.frame(0);
        assert_eq!(controller.max_offset(), 0.);
        mouse(&mut scene, 10, 50.);
        assert_eq!(thumb(&scene.frame(310)), None);
        touch(&mut scene, 320, PointerPhase::Down, 50.);
        touch(&mut scene, 330, PointerPhase::Up, 50.);
        assert_eq!(
            taps.get(),
            1,
            "{axis:?}: transparent edge must not steal the tap"
        );
        assert_eq!(controller.offset(), 0.);

        revision.set(1);
        scene.frame(340);
        assert_eq!(controller.max_offset(), 200.);
        mouse(&mut scene, 350, 50.);
        scene.frame(350);
        assert!(thumb(&scene.frame(650)).is_some());
        touch(&mut scene, 660, PointerPhase::Down, 50.);
        assert!(controller.current_activity_id().is_some());
        touch(&mut scene, 670, PointerPhase::Move, 60.);
        assert!(controller.offset() > 0.);
        touch(&mut scene, 680, PointerPhase::Up, 60.);
        controller.jump_to(0.);
        scene.frame(690);

        let near_end = axis.main_extent(SIZE) - 10.;
        touch(&mut scene, 700, PointerPhase::Down, near_end);
        touch(&mut scene, 710, PointerPhase::Up, near_end);
        scene.frame(710);
        scene.frame(830);
        assert_eq!(controller.offset(), 200., "{axis:?} track tap");
        assert_eq!(taps.get(), 1);
    }
}

#[test]
fn cross_axis_margin_moves_the_thumb_inward_and_expands_the_track_without_ink() {
    let controller = ScrollController::new();
    let mut raw = RawScrollbar::new(controller.clone());
    raw.set_style(RawScrollbarStyle {
        thumb_visibility: Some(true),
        cross_axis_margin: 30.,
        ..RawScrollbarStyle::default()
    });
    let view = SingleChildScrollView::new(Widget::box_(Size::new(1000., 1000.), Color::WHITE))
        .controller(controller.clone());
    let mut scene = Scene {
        runtime: Runtime::new(
            Directionality::new(TextDirection::Ltr, raw.clone().with_child(view)).into(),
        )
        .unwrap(),
        controller,
        at: Instant::now(),
    };
    scene.frame(0);
    let list = scene.frame(300);
    let expected = Rect::from_origin_size(Offset::new(764., 0.), Size::new(6., 360.));
    assert_eq!(thumb(&list), Some(expected));
    assert!(!list.expanded().commands().iter().any(|command| {
        matches!(
            command,
            PaintCommand::StrokePath { .. } | PaintCommand::Border { .. }
        )
    }));

    raw.tick(scene.at);
    raw.tick(scene.at + Duration::from_millis(300));
    let geometry = raw.geometry(SIZE);
    assert_eq!(geometry.thumb, expected);
    assert_eq!(
        geometry.track,
        Rect::from_origin_size(Offset::new(734., 0.), Size::new(66., 600.))
    );
    scene.touch(310, PointerPhase::Down, 550.);
    scene.touch(320, PointerPhase::Up, 550.);
    scene.frame(320);
    scene.frame(440);
    assert_eq!(scene.controller.offset(), 400.);
}

#[test]
fn a_visible_scrollbar_respects_never_scrollable_physics_for_thumb_and_track() {
    use incular_config::TargetPlatform;
    use incular_scroll::ScrollPhysics;

    let mut scene =
        with_thumb_drag_platform(TargetPlatform::Linux, ScrollPhysics::NEVER_SCROLLABLE);
    assert_eq!(thumb(&scene.frame(300)), Some(rect(0., 90.)));
    scene.touch(310, PointerPhase::Down, 45.);
    scene.frame(580);
    scene.touch(600, PointerPhase::Move, 55.);
    scene.frame(620);
    scene.touch(650, PointerPhase::Up, 55.);
    assert_eq!(scene.controller.offset(), 0.);

    scene.touch(700, PointerPhase::Down, 550.);
    scene.touch(720, PointerPhase::Up, 550.);
    scene.frame(720);
    assert_eq!(thumb(&scene.frame(850)), Some(rect(0., 90.)));
    assert_eq!(scene.controller.offset(), 0.);

    assert!(
        scene.controller.jump_to(100.),
        "programmatic scrolling is unaffected"
    );
    assert_eq!(scene.controller.offset(), 100.);
}

fn variable_extent_scrollbar(initial: f32, next: f32) -> Scene {
    use incular_config::TargetPlatform;
    use incular_widgets::{CustomScrollView, Sliver, SliverList};

    let controller = ScrollController::new();
    let sliver: Box<dyn Sliver> = Box::new(SliverList::builder(100, move |index| {
        Widget::box_(
            Size::new(800., if index < 10 { initial } else { next }),
            Color::WHITE,
        )
    }));
    let view = CustomScrollView::new([sliver]).controller(controller.clone());
    scroll_position_scene(controller, view, TargetPlatform::Linux)
}

#[test]
fn the_dragged_thumb_follows_the_pointer_when_the_extent_grows() {
    let mut scene = variable_extent_scrollbar(100., 500.);
    assert_eq!(scene.controller.offset(), 0.);
    scene.frame(300);
    scene.touch(310, PointerPhase::Down, 5.);
    scene.frame(600);
    scene.touch(610, PointerPhase::Move, 105.);
    for time in [610, 626, 642] {
        scene.frame(time);
    }
    let first_metrics = scene.controller.metrics();
    scene.touch(650, PointerPhase::Move, 205.);
    for time in [650, 666, 682] {
        scene.frame(time);
    }
    scene.touch(690, PointerPhase::Up, 205.);
    assert!(
        scene.controller.offset() > 46_000. / 3.,
        "first metrics {first_metrics:?}, final metrics {:?}",
        scene.controller.metrics(),
    );
    let actual = thumb(&scene.frame(710)).unwrap();
    assert_eq!(actual.size, Size::new(6., 18.));
    assert_eq!(actual.origin.x, 794.);
    assert!((actual.origin.y - 200.).abs() < 0.01, "{actual:?}");
}

#[test]
fn another_forward_thumb_sample_never_reverses_after_the_extent_shrinks() {
    let mut scene = variable_extent_scrollbar(500., 100.);
    assert_eq!(scene.controller.offset(), 0.);
    scene.frame(300);
    scene.touch(310, PointerPhase::Down, 5.);
    scene.frame(600);
    scene.touch(610, PointerPhase::Move, 105.);
    for time in [610, 626, 642] {
        scene.frame(time);
    }
    let previous = scene.controller.offset();
    let previous_metrics = scene.controller.metrics();
    assert!(previous > 46_000. / 6., "first position: {previous}");
    scene.touch(650, PointerPhase::Move, 205.);
    for time in [650, 666, 682] {
        scene.frame(time);
    }
    scene.touch(690, PointerPhase::Up, 205.);
    scene.frame(710);
    assert!(
        scene.controller.offset() > previous,
        "next metrics {:?} must advance from {previous_metrics:?}",
        scene.controller.metrics()
    );
}

#[test]
fn a_fast_thumb_release_is_ballistic_only_on_mobile_in_both_axes_and_directions() {
    use incular_config::{Axis, TargetPlatform};
    use incular_widgets::{CustomScrollView, Sliver, SliverList};

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::Windows,
        TargetPlatform::MacOs,
        TargetPlatform::Fuchsia,
    ] {
        for (axis, extent, distance, from_end) in [
            (Axis::Vertical, 600., 60., 545.),
            (Axis::Horizontal, 800., 80., 794.),
        ] {
            for reverse in [false, true] {
                let controller = ScrollController::new();
                let rows: Box<dyn Sliver> = Box::new(SliverList::builder(10, |_| {
                    Widget::box_(Size::new(100., 100.), Color::WHITE)
                }));
                let view = CustomScrollView::new([rows])
                    .controller(controller.clone())
                    .scroll_direction(axis)
                    .reverse(reverse);
                let mut scene = scroll_position_scene(controller, view, platform);
                let is_mobile = matches!(platform, TargetPlatform::Android | TargetPlatform::Ios);
                let end = 1000. - extent;
                for from_max in [false, true] {
                    let initial = if from_max { end } else { 0. };
                    scene.controller.jump_to(initial);
                    let at = if from_max { 2000 } else { 0 };
                    scene.frame(at + 300);
                    let positive_screen = from_max == reverse;
                    let point = if positive_screen { 45. } else { from_end };
                    let drift = if positive_screen { distance } else { -distance };
                    let (begin, cross) = (point, if axis == Axis::Vertical { 797. } else { 597. });
                    let drag = |scene: &mut Scene, ms, phase, main| {
                        let (x, y) = if axis == Axis::Vertical {
                            (cross, main)
                        } else {
                            (main, cross)
                        };
                        scene.pointer(at + ms, phase, PointerDeviceKind::Touch, x, y);
                    };
                    drag(&mut scene, 310, PointerPhase::Down, begin);
                    scene.frame(at + 570);
                    let travel_time = (f64::from(distance) / 500. * 1000.) as u64;
                    for n in 1..=12 {
                        let elapsed = travel_time * n / 12;
                        drag(
                            &mut scene,
                            570 + elapsed,
                            PointerPhase::Move,
                            begin + drift * n as f32 / 12.,
                        );
                        scene.frame(at + 570 + elapsed);
                    }
                    let logical_direction = if from_max { -1. } else { 1. };
                    let drag_offset = initial + logical_direction * 100.;
                    assert!(
                        (scene.controller.offset() - drag_offset).abs() < 0.01,
                        "{platform:?} {axis:?} reverse={reverse} from_max={from_max}: expected {drag_offset} before release, got {}",
                        scene.controller.offset(),
                    );
                    let dragging = scene.controller.current_activity_id().unwrap();
                    let release = 570 + travel_time + 1;
                    drag(&mut scene, release, PointerPhase::Up, begin + drift);
                    assert_eq!(
                        scene.controller.current_activity_id(),
                        is_mobile.then_some(dragging),
                        "release continues the existing activity only on mobile",
                    );
                    for time in (release..release + 950).step_by(16) {
                        scene.frame(at + time);
                    }
                    let after = scene.controller.offset();
                    if is_mobile {
                        assert!(
                            (after - drag_offset) * logical_direction > 1.,
                            "{platform:?} {axis:?} reverse={reverse} from_max={from_max}: {after}"
                        );
                    } else {
                        assert!(
                            (after - drag_offset).abs() < 0.01,
                            "{platform:?} {axis:?} reverse={reverse} from_max={from_max}: {after}"
                        );
                    }
                }
            }
        }
    }
}
