//! Real pointer and paint parity for the nested scroll coordinator.

use std::time::{Duration, Instant};

use incular_config::{Clip, Constraints, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Rect, Size,
};
use incular_rendering::{ClipCoverage, DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_widgets::{
    Directionality, ListView, NestedScrollView, Sliver, SliverToBoxAdapter, Widget,
    internal::{Key, RenderKind},
};

const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};
const VIEW: Key = Key::Value(6980);
const HEADER: Key = Key::Value(6981);

fn tree(outer: &ScrollController, body: Widget, height: f32, clip: Option<Clip>) -> Widget {
    let header: Box<dyn Sliver> = Box::new(SliverToBoxAdapter::new(
        Widget::box_(Size::new(800., height), Color::WHITE).with_key(HEADER),
    ));
    let mut view = NestedScrollView::new([header], body).controller(outer.clone());
    if let Some(clip) = clip {
        view = view.clip_behavior(clip);
    }
    Directionality::new(TextDirection::Ltr, Widget::from(view).with_key(VIEW)).into()
}

fn pointer(runtime: &mut Runtime, time: Instant, phase: PointerPhase, y: f32) {
    let contact = matches!(phase, PointerPhase::Down | PointerPhase::Move);
    let _ = runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 2,
            kind: PointerDeviceKind::Touch,
            position: Offset::new(20., y),
            phase,
            buttons: if contact { PRIMARY_POINTER_BUTTON } else { 0 },
            button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                .then_some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::default(),
        },
        time,
    );
}

#[test]
fn the_body_only_moves_after_the_outer_header_extent_has_been_consumed() {
    for (drag, expected) in [(54., (54., 0.)), (104., (104., 0.)), (154., (104., 50.))] {
        let outer = ScrollController::new();
        let inner = ScrollController::new().with_nested_scope_participation(true);
        let body = ListView::builder(40, |_| Widget::box_(Size::new(800., 60.), Color::WHITE))
            .item_extent(60.)
            .controller(inner.clone());
        let mut runtime = Runtime::new(tree(&outer, body.into(), 104., None)).unwrap();
        let start = Instant::now();
        runtime
            .run_frame_at(Constraints::tight(SIZE), start)
            .unwrap();
        assert_eq!((outer.offset(), inner.offset()), (0., 0.));
        assert_eq!(outer.max_offset(), 104.);
        let header = runtime.tree().element_with_key(&HEADER).unwrap();
        assert_eq!(
            runtime.tree().element_bounds(header).unwrap().size.height,
            104.
        );
        pointer(
            &mut runtime,
            start + Duration::from_millis(10),
            PointerPhase::Down,
            105.,
        );
        pointer(
            &mut runtime,
            start + Duration::from_millis(26),
            PointerPhase::Move,
            105. - drag,
        );
        runtime
            .run_frame_at(Constraints::tight(SIZE), start + Duration::from_millis(26))
            .unwrap();
        assert_eq!((outer.offset(), inner.offset()), expected, "{drag} px");
        assert_eq!(
            runtime.tree().element_bounds(header).unwrap().size.height,
            104.
        );
        pointer(
            &mut runtime,
            start + Duration::from_millis(526),
            PointerPhase::Up,
            105. - drag,
        );
    }
}

fn clip_commands(paint: &DisplayList) -> Vec<(Rect, ClipCoverage)> {
    paint
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushClip { rect } => Some((*rect, ClipCoverage::HardEdge)),
            PaintCommand::PushClipRRect {
                rrect, coverage, ..
            } => Some((rrect.rect, *coverage)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_retained_viewport_forwards_its_updated_clip_to_paint() {
    let outer = ScrollController::new();
    let child = Widget::box_(Size::new(800., 2000.), Color::WHITE);
    let build = |clip| tree(&outer, child.clone(), 104., clip);
    let mut runtime = Runtime::new(build(None)).unwrap();
    let start = Instant::now();
    let view = Constraints::tight(SIZE);
    let clip_rect = Rect::from_origin_size(Offset::ZERO, SIZE);
    let config = |runtime: &Runtime| {
        let tree = runtime.tree();
        let id = tree
            .render_id(tree.element_with_key(&VIEW).unwrap())
            .unwrap();
        let Some(RenderKind::SliverViewport { config }) = tree.render_object_kind(id) else {
            panic!("NestedScrollView must own a sliver viewport")
        };
        (id, config.clip_behavior())
    };

    let first = runtime.run_frame_at(view, start).unwrap().0;
    let (id, clip) = config(&runtime);
    assert_eq!(clip, Clip::HardEdge);
    assert_eq!(clip_commands(&first), [(clip_rect, ClipCoverage::HardEdge)]);

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, build(Some(Clip::AntiAlias)))
        .unwrap();
    let updated = runtime
        .run_frame_at(view, start + Duration::from_millis(16))
        .unwrap()
        .0;
    assert_eq!(config(&runtime), (id, Clip::AntiAlias));
    assert_eq!(
        clip_commands(&updated),
        [(clip_rect, ClipCoverage::AntiAlias)]
    );
}

#[test]
fn a_resizing_header_uses_its_full_outer_extent_before_the_body_moves() {
    use incular_widgets::{SliverHeaderScrollBehavior, SliverResizingHeader};

    for (drag, offsets) in [(150., (150., 0.)), (200., (200., 0.)), (250., (200., 50.))] {
        let outer = ScrollController::new();
        let inner = ScrollController::new().with_nested_scope_participation(true);
        let header: Box<dyn Sliver> = Box::new(
            SliverResizingHeader::new(
                104.,
                200.,
                Widget::box_(Size::new(800., 200.), Color::WHITE).with_key(HEADER),
            )
            .scroll_behavior(SliverHeaderScrollBehavior::Scroll),
        );
        let body = ListView::builder(40, |_| Widget::box_(Size::new(800., 60.), Color::WHITE))
            .item_extent(60.)
            .controller(inner.clone());
        let nested = NestedScrollView::new([header], body).controller(outer.clone());
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, nested).into()).unwrap();
        let constraints = Constraints::tight(SIZE);
        let start = Instant::now();
        runtime.run_frame_at(constraints, start).unwrap();
        let header = runtime.tree().element_with_key(&HEADER).unwrap();
        assert_eq!(
            runtime.tree().element_bounds(header).unwrap().size.height,
            200.
        );
        assert_eq!((outer.offset(), inner.offset()), (0., 0.));
        pointer(
            &mut runtime,
            start + Duration::from_millis(10),
            PointerPhase::Down,
            201.,
        );
        pointer(
            &mut runtime,
            start + Duration::from_millis(26),
            PointerPhase::Move,
            201. - drag,
        );
        runtime
            .run_frame_at(constraints, start + Duration::from_millis(26))
            .unwrap();
        assert_eq!((outer.offset(), inner.offset()), offsets, "{drag} px");
        assert_eq!(
            runtime.tree().element_bounds(header).unwrap().size.height,
            104.
        );
        pointer(
            &mut runtime,
            start + Duration::from_millis(526),
            PointerPhase::Up,
            201. - drag,
        );
    }
}

fn inertia_cancel(runtime: &mut Runtime, time: Instant, position: Offset) {
    use incular_widgets::internal::{PointerData, PointerDataChange, PointerDataSignal};

    runtime.handle_pointer_data_packet(
        88,
        1.,
        [PointerData {
            view_id: 88,
            pointer: 3,
            device: 3,
            kind: PointerDeviceKind::Trackpad,
            physical_position: position,
            signal: PointerDataSignal::ScrollInertiaCancel,
            ..PointerData::new(PointerDataChange::Hover, time)
        }],
    );
}

#[test]
fn an_inertia_cancel_packet_does_not_displace_either_nested_position() {
    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let body = ListView::builder(40, |_| Widget::box_(Size::new(800., 60.), Color::WHITE))
        .item_extent(60.)
        .controller(inner.clone());
    let mut runtime = Runtime::new(tree(&outer, body.into(), 104., None)).unwrap();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let constraints = Constraints::tight(SIZE);
    runtime.run_frame_at(constraints, at(0)).unwrap();
    pointer(&mut runtime, at(10), PointerPhase::Down, 105.);
    pointer(&mut runtime, at(26), PointerPhase::Move, -49.);
    runtime.run_frame_at(constraints, at(26)).unwrap();
    assert_eq!((outer.offset(), inner.offset()), (104., 50.));

    inertia_cancel(&mut runtime, at(30), Offset::new(20., 105.));
    runtime.run_frame_at(constraints, at(30)).unwrap();
    assert_eq!((outer.offset(), inner.offset()), (104., 50.));
    pointer(&mut runtime, at(526), PointerPhase::Cancel, -49.);
}

#[test]
fn inertia_cancel_stops_an_active_scroll_without_adding_a_delta() {
    use incular_animation::Curve;

    let controller = ScrollController::new();
    let list = ListView::builder(30, |_| Widget::box_(Size::new(800., 100.), Color::WHITE))
        .item_extent(100.)
        .controller(controller.clone());
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, list).into()).unwrap();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let constraints = Constraints::tight(SIZE);
    runtime.run_frame_at(constraints, at(0)).unwrap();
    assert!(controller.animate_to(600., Duration::from_secs(1), Curve::Linear));
    runtime.run_frame_at(constraints, at(16)).unwrap();
    runtime.run_frame_at(constraints, at(300)).unwrap();
    let moving = controller.offset();
    assert!(moving > 0. && moving < 600.);
    assert!(controller.is_scrolling());

    inertia_cancel(&mut runtime, at(310), Offset::new(400., 300.));
    assert_eq!(controller.offset(), moving);
    runtime.run_frame_at(constraints, at(330)).unwrap();
    runtime.run_frame_at(constraints, at(1300)).unwrap();
    assert_eq!(controller.offset(), moving);
    assert!(!controller.is_scrolling());
}

#[test]
fn never_scrollable_physics_prevents_header_motion() {
    use incular_scroll::ScrollPhysics;
    use incular_widgets::{SliverHeaderScrollBehavior, SliverResizingHeader};

    for allow_user in [false, true] {
        let controller = ScrollController::new();
        let header: Box<dyn Sliver> = Box::new(
            SliverResizingHeader::new(
                56.,
                56.,
                Widget::box_(Size::new(800., 56.), Color::WHITE).with_key(HEADER),
            )
            .scroll_behavior(SliverHeaderScrollBehavior::Floating),
        );
        let physics = if allow_user {
            ScrollPhysics::CLAMPING
        } else {
            ScrollPhysics::CLAMPING.never_scrollable()
        };
        let view = NestedScrollView::new([header], Widget::box_(SIZE, Color::WHITE))
            .controller(controller.clone())
            .physics(physics);
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
        let at = Instant::now();
        let constraints = Constraints::tight(SIZE);
        runtime.run_frame_at(constraints, at).unwrap();
        assert!(controller.has_clients());
        let header = runtime.tree().element_with_key(&HEADER).unwrap();
        let first = runtime.tree().element_bounds(header).unwrap();
        pointer(
            &mut runtime,
            at + Duration::from_millis(10),
            PointerPhase::Down,
            28.,
        );
        pointer(
            &mut runtime,
            at + Duration::from_millis(26),
            PointerPhase::Move,
            8.,
        );
        pointer(
            &mut runtime,
            at + Duration::from_millis(36),
            PointerPhase::Move,
            -172.,
        );
        runtime
            .run_frame_at(constraints, at + Duration::from_millis(36))
            .unwrap();
        if allow_user {
            assert!(controller.offset() > 0.);
        } else {
            assert_eq!(controller.offset(), 0.);
            assert_eq!(runtime.tree().element_bounds(header).unwrap(), first);
        }
        pointer(
            &mut runtime,
            at + Duration::from_millis(536),
            PointerPhase::Up,
            -172.,
        );
    }
}

#[test]
fn an_explicit_outer_controller_keeps_header_motion_separate_from_body_selection() {
    use incular_animation::Curve;
    use incular_widgets::{SliverHeaderScrollBehavior, SliverResizingHeader};
    use std::{cell::Cell, rc::Rc};

    let outer = ScrollController::new().with_initial_scroll_offset(50.);
    let observed = Rc::new(Cell::new(None));
    let _updates = outer.add_position_listener({
        let observed = observed.clone();
        let outer = outer.clone();
        move || observed.set(Some(outer.offset()))
    });
    let selection = Rc::new(Cell::new(0));
    let inners: [ScrollController; 4] =
        std::array::from_fn(|_| ScrollController::new().with_nested_scope_participation(true));
    let body = Widget::stateful_builder(selection.clone(), {
        let selection = selection.clone();
        let inners = inners.clone();
        move |_| {
            let tab = selection.get() as usize;
            ListView::builder(40, move |index| {
                Widget::box_(Size::new(800., 60.), Color::WHITE)
                    .with_key(Key::Value(5_000 + 100 * tab as u64 + index as u64))
            })
            .item_extent(60.)
            .controller(inners[tab].clone())
            .into()
        }
    });
    let header: Box<dyn Sliver> = Box::new(
        SliverResizingHeader::new(
            104.,
            200.,
            Widget::box_(Size::new(800., 200.), Color::WHITE).with_key(HEADER),
        )
        .scroll_behavior(SliverHeaderScrollBehavior::Scroll),
    );
    let view = NestedScrollView::new([header], body).controller(outer.clone());
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let constraints = Constraints::tight(SIZE);
    let height = |runtime: &Runtime| {
        let tree = runtime.tree();
        tree.element_bounds(tree.element_with_key(&HEADER).unwrap())
            .unwrap()
            .size
            .height
    };
    runtime.run_frame_at(constraints, at(0)).unwrap();
    assert_eq!(
        (outer.min_offset(), outer.offset(), outer.max_offset()),
        (0., 50., 200.)
    );
    assert_eq!(height(&runtime), 150.);

    assert!(outer.jump_to(0.));
    runtime.run_frame_at(constraints, at(10)).unwrap();
    assert_eq!(observed.get(), Some(0.));
    assert_eq!(height(&runtime), 200.);
    assert!(outer.animate_to(50., Duration::from_millis(100), Curve::Linear));
    for (ms, offset, expected_height) in [(20, 0., 200.), (70, 25., 175.), (120, 50., 150.)] {
        runtime.run_frame_at(constraints, at(ms)).unwrap();
        assert_eq!(observed.get(), Some(offset));
        assert_eq!(height(&runtime), expected_height);
    }

    assert!(outer.jump_to(200.));
    for (tab, inner) in inners.iter().enumerate() {
        selection.set(tab as u64);
        runtime
            .run_frame_at(constraints, at(150 + 16 * tab as u64))
            .unwrap();
        let tree = runtime.tree();
        let first = tree
            .element_with_key(&Key::Value(5_000 + 100 * tab as u64))
            .unwrap();
        assert!(
            tree.element_bounds(first)
                .unwrap()
                .intersects(Rect::from_origin_size(Offset::ZERO, SIZE))
        );
        assert!(inner.has_clients());
        assert_eq!(inner.offset(), 0.);
        assert_eq!(outer.offset(), 200.);
        assert_eq!(observed.get(), Some(200.));
    }
}

const FIRST_BOUNCE: Key = Key::Value(6_099);
const SECOND_BOUNCE: Key = Key::Value(6_100);

struct BounceScene {
    runtime: Runtime,
    outer: ScrollController,
    inner: ScrollController,
    start: Instant,
}

impl BounceScene {
    fn new(platform: incular_config::TargetPlatform) -> Self {
        use incular_widgets::{ScrollBehavior, ScrollConfiguration, SliverResizingHeader};
        let outer = ScrollController::new();
        let inner = ScrollController::new().with_nested_scope_participation(true);
        let header: Box<dyn Sliver> = Box::new(SliverResizingHeader::new(
            104.,
            200.,
            Widget::box_(Size::new(800., 200.), Color::WHITE).with_key(HEADER),
        ));
        let rows = [
            Widget::box_(Size::new(800., 300.), Color::WHITE).with_key(FIRST_BOUNCE),
            Widget::box_(Size::new(800., 200.), Color::BLACK).with_key(SECOND_BOUNCE),
            Widget::box_(Size::new(800., 100.), Color::WHITE),
            Widget::box_(Size::new(800., 50.), Color::WHITE),
        ];
        let body = ListView::new(rows).controller(inner.clone());
        let view = ScrollConfiguration::new(
            NestedScrollView::new([header], body).controller(outer.clone()),
        )
        .behavior(ScrollBehavior::new().platform(platform).scrollbars(false));
        let runtime = Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
        let mut scene = Self {
            runtime,
            outer,
            inner,
            start: Instant::now(),
        };
        scene.frame(0);
        scene
    }

    fn frame_at(&mut self, at: Instant) {
        self.runtime
            .run_frame_at(Constraints::tight(SIZE), at)
            .unwrap();
    }

    fn frame(&mut self, ms: u64) {
        self.frame_at(self.start + Duration::from_millis(ms));
    }

    fn touch(&mut self, ms: u64, phase: PointerPhase, y: f32) {
        pointer(
            &mut self.runtime,
            self.start + Duration::from_millis(ms),
            phase,
            y,
        );
    }

    fn bounds(&self, key: &Key) -> Option<Rect> {
        let tree = self.runtime.tree();
        tree.element_with_key(key)
            .and_then(|element| tree.element_bounds(element))
    }

    fn second_visible(&self) -> bool {
        self.bounds(&SECOND_BOUNCE)
            .is_some_and(|bounds| bounds.intersects(Rect::from_origin_size(Offset::ZERO, SIZE)))
    }

    fn fling(&mut self, start: Instant, y: f32, displacement: f32, speed: f32) -> Instant {
        // WidgetTester.flingFrom samples 50 equal movement intervals.
        let step = Duration::from_secs_f32(displacement.abs() / (50. * speed));
        pointer(&mut self.runtime, start, PointerPhase::Down, y);
        let mut since_frame = Duration::ZERO;
        for sample in 0..=50 {
            let at = start + step * sample;
            pointer(
                &mut self.runtime,
                at,
                PointerPhase::Move,
                y + displacement * sample as f32 / 50.,
            );
            since_frame += step;
            if since_frame > Duration::from_millis(16) {
                self.frame_at(at);
                since_frame = Duration::ZERO;
            }
        }
        let end = start + step * 51;
        pointer(&mut self.runtime, end, PointerPhase::Up, y + displacement);
        end
    }
}

#[test]
fn a_bouncing_inner_body_brings_its_second_row_back_after_release() {
    use incular_config::TargetPlatform;
    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        let mut scene = BounceScene::new(platform);
        assert!(scene.second_visible());
        assert_eq!(scene.bounds(&HEADER).unwrap().size.height, 200.);

        scene.touch(500, PointerPhase::Down, 350.);
        scene.touch(516, PointerPhase::Move, 550.);
        scene.frame(516);
        assert_eq!(scene.outer.offset(), 0., "{platform:?}");
        assert!(scene.inner.offset() < 0., "{platform:?}");
        assert!(
            !scene.second_visible(),
            "{platform:?}: {}",
            scene.inner.offset()
        );
        scene.frame(1516);
        assert!(
            !scene.second_visible(),
            "{platform:?}: the held pan cannot spring back"
        );
        scene.touch(1520, PointerPhase::Up, 550.);
        for frame in 0..250 {
            scene.frame(1520 + 16 * frame);
            if !scene.runtime.frame_requested() {
                break;
            }
        }
        assert_eq!(
            (scene.outer.offset(), scene.inner.offset()),
            (0., 0.),
            "{platform:?}"
        );
        assert!(scene.second_visible(), "{platform:?}");
    }
}

#[test]
fn catching_a_nested_spring_with_a_fast_upward_fling_keeps_the_header_expanded() {
    use incular_config::TargetPlatform;

    for (platform, distance) in [(TargetPlatform::Ios, 200.), (TargetPlatform::MacOs, 400.)] {
        let mut scene = BounceScene::new(platform);
        assert!(scene.second_visible());
        scene.frame(250);
        let first = scene.bounds(&FIRST_BOUNCE).unwrap();
        let center = first.origin.y + first.size.height / 2.;
        scene.touch(300, PointerPhase::Down, center);
        scene.touch(320, PointerPhase::Move, center + distance);
        scene.touch(330, PointerPhase::Up, center + distance);
        scene.frame(330);
        assert_eq!(scene.bounds(&HEADER).unwrap().size.height, 200.);
        let end = scene.fling(
            scene.start + Duration::from_millis(330),
            center,
            -80.,
            50000.,
        );
        scene.frame_at(end + Duration::from_millis(20));
        assert!(
            scene.bounds(&FIRST_BOUNCE).unwrap().origin.y > first.origin.y,
            "{platform:?}"
        );
        assert_eq!(scene.bounds(&HEADER).unwrap().size.height, 200.);
    }
}

#[test]
fn catching_an_overscrolled_fling_holds_the_displaced_body_until_the_next_motion() {
    use incular_config::TargetPlatform;

    for (platform, speed) in [
        (TargetPlatform::Ios, 5000.),
        (TargetPlatform::MacOs, 15000.),
    ] {
        let mut scene = BounceScene::new(platform);
        assert!(scene.second_visible());
        scene.frame(250);
        let first = scene.bounds(&FIRST_BOUNCE).unwrap();
        let center = first.origin.y + first.size.height / 2.;
        let end = scene.fling(
            scene.start + Duration::from_millis(250),
            center,
            200.,
            speed,
        );
        for delay in [10, 20, 30] {
            scene.frame_at(end + Duration::from_millis(delay));
        }
        assert!(!scene.second_visible(), "{platform:?}");
        let hold = end + Duration::from_millis(30);
        pointer(&mut scene.runtime, hold, PointerPhase::Down, center);
        let previous = scene.inner.offset();
        scene.frame_at(hold + Duration::from_millis(5000));
        assert_eq!(scene.inner.offset(), previous, "{platform:?}");
        assert!(!scene.second_visible(), "{platform:?}");
        pointer(
            &mut scene.runtime,
            hold + Duration::from_millis(5000),
            PointerPhase::Move,
            center + 50.,
        );
        scene.frame_at(hold + Duration::from_millis(5010));
        scene.frame_at(hold + Duration::from_millis(5020));
        assert!(!scene.second_visible(), "{platform:?}");
        scene.frame_at(hold + Duration::from_millis(6020));
        assert!(!scene.second_visible(), "{platform:?}");
    }
}

fn wheel(runtime: &mut Runtime, time: Instant, y: f32, delta: f32) {
    let _ = runtime.handle_input_at(
        InputEvent::ScrollAt {
            position: Offset::new(20., y),
            delta: Offset::new(0., delta),
        },
        time,
    );
}

#[test]
fn wheel_on_the_body_or_header_continues_collapsing_the_outer_header() {
    use incular_config::TargetPlatform;

    let mut scene = BounceScene::new(TargetPlatform::Linux);
    assert!(scene.second_visible());
    assert_eq!(scene.bounds(&HEADER).unwrap().size.height, 200.);
    for (ms, y, header) in [(250, 201., 180.), (500, 179., 160.), (750, 179., 140.)] {
        wheel(
            &mut scene.runtime,
            scene.start + Duration::from_millis(ms),
            y,
            20.,
        );
        scene.frame(ms);
        assert_eq!(scene.bounds(&HEADER).unwrap().size.height, header);
        assert_eq!(
            (scene.outer.offset(), scene.inner.offset()),
            (200. - header, 0.)
        );
    }
}

#[test]
fn wheel_clamps_the_coordinated_pair_even_after_selecting_a_different_body() {
    use incular_config::TargetPlatform;
    use incular_widgets::{ScrollBehavior, ScrollConfiguration, SliverResizingHeader};
    use std::{cell::Cell, rc::Rc};

    let outer = ScrollController::new();
    let short = ScrollController::new().with_nested_scope_participation(true);
    let tall = ScrollController::new().with_nested_scope_participation(true);
    let selection = Rc::new(Cell::new(0));
    const TALL_ROW: Key = Key::Value(6_120);
    let body = Widget::stateful_builder(selection.clone(), {
        let (selection, short, tall) = (selection.clone(), short.clone(), tall.clone());
        move |_| {
            if selection.get() == 0 {
                ListView::new([Widget::box_(Size::new(800., 650.), Color::WHITE)])
                    .controller(short.clone())
                    .into()
            } else {
                ListView::new([
                    Widget::box_(Size::new(800., 10000.), Color::WHITE).with_key(TALL_ROW)
                ])
                .controller(tall.clone())
                .into()
            }
        }
    });
    let header: Box<dyn Sliver> = Box::new(SliverResizingHeader::new(
        104.,
        200.,
        Widget::box_(Size::new(800., 200.), Color::WHITE),
    ));
    let nested = NestedScrollView::new([header], body).controller(outer.clone());
    let widget = ScrollConfiguration::new(nested)
        .behavior(ScrollBehavior::new().platform(TargetPlatform::Ios));
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, widget).into()).unwrap();
    let at = Instant::now();
    let time = |ms| at + Duration::from_millis(ms);
    let constraints = Constraints::tight(SIZE);
    runtime.run_frame_at(constraints, time(0)).unwrap();
    wheel(&mut runtime, time(10), 300., 20.);
    assert_eq!((outer.offset(), short.offset()), (20., 0.));
    wheel(&mut runtime, time(20), 300., -40.);
    assert_eq!((outer.offset(), short.offset()), (0., 0.));
    selection.set(1);
    runtime.run_frame_at(constraints, time(25)).unwrap();
    assert!(!short.has_clients());
    assert!(tall.has_clients());

    wheel(&mut runtime, time(30), 300., 1_000_000.);
    runtime.run_frame_at(constraints, time(30)).unwrap();
    assert_eq!(
        (outer.offset(), tall.offset()),
        (outer.max_offset(), tall.max_offset())
    );
    let tree = runtime.tree();
    let row = tree.element_with_key(&TALL_ROW).unwrap();
    let painted = tree.element_bounds(row).unwrap();
    assert!(painted.intersects(Rect::from_origin_size(Offset::ZERO, SIZE)));
}

#[test]
fn a_coordinated_wheel_sample_notifies_both_positions_before_and_after_updates() {
    use incular_scroll::ScrollNotificationType::{End, Start, Update};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let trace = Rc::new(RefCell::new(Vec::new()));
    let listener = |name, position: &ScrollController| {
        let trace = trace.clone();
        position.add_notification_listener(move |event| {
            if matches!(event.kind, Start | Update | End) {
                trace.borrow_mut().push((name, event.kind));
            }
            false
        })
    };
    let (_outer, _inner) = (listener('o', &outer), listener('i', &inner));
    let body = ListView::builder(30, |_| Widget::box_(Size::new(800., 48.), Color::WHITE))
        .item_extent(48.)
        .controller(inner.clone());
    let scrolled = Rc::new(Cell::new(false));
    let nested = NestedScrollView::new(std::iter::empty::<Box<dyn Sliver>>(), body)
        .controller(outer.clone())
        .header_sliver_builder({
            let scrolled = scrolled.clone();
            move |_, is_scrolled| {
                scrolled.set(is_scrolled);
                vec![Box::new(SliverToBoxAdapter::new(Widget::box_(
                    Size::new(800., 250.),
                    Color::WHITE,
                )))]
            }
        });
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, nested).into()).unwrap();
    let at = Instant::now();
    runtime.run_frame_at(Constraints::tight(SIZE), at).unwrap();
    assert!(!scrolled.get());
    wheel(&mut runtime, at + Duration::from_millis(1), 300., 300.);
    assert_eq!((outer.offset(), inner.offset()), (250., 50.));
    assert_eq!(
        *trace.borrow(),
        [
            ('o', Start),
            ('i', Start),
            ('o', Update),
            ('i', Update),
            ('o', End),
            ('i', End)
        ]
    );
    runtime
        .run_frame_at(Constraints::tight(SIZE), at + Duration::from_millis(16))
        .unwrap();
    assert!(scrolled.get());
    wheel(&mut runtime, at + Duration::from_millis(20), 300., -50.);
    runtime
        .run_frame_at(Constraints::tight(SIZE), at + Duration::from_millis(36))
        .unwrap();
    assert_eq!((outer.offset(), inner.offset()), (250., 0.));
    assert!(!scrolled.get());
}

#[test]
fn outer_position_listener_observes_shared_touch_and_wheel_directions() {
    use std::{cell::Cell, rc::Rc};

    let mut scene = BounceScene::new(incular_config::TargetPlatform::Linux);
    let last_direction = Rc::new(Cell::new(0));
    let outer = scene.outer.clone();
    let sample = last_direction.clone();
    let _listener = scene.outer.add_position_listener(move || {
        let direction = outer.user_scroll_direction_sign();
        if direction != 0 {
            sample.set(direction);
        }
    });

    scene.touch(10, PointerPhase::Down, 300.);
    scene.touch(26, PointerPhase::Move, 280.);
    scene.touch(526, PointerPhase::Up, 280.);
    assert_eq!(last_direction.get(), 1, "touch toward the trailing edge");

    last_direction.set(0);
    wheel(
        &mut scene.runtime,
        scene.start + Duration::from_millis(550),
        300.,
        20.,
    );
    assert_eq!(last_direction.get(), 1, "wheel toward the trailing edge");

    last_direction.set(0);
    scene.touch(600, PointerPhase::Down, 300.);
    scene.touch(616, PointerPhase::Move, 320.);
    scene.touch(1116, PointerPhase::Up, 320.);
    assert_eq!(last_direction.get(), -1, "touch toward the leading edge");

    last_direction.set(0);
    wheel(
        &mut scene.runtime,
        scene.start + Duration::from_millis(1140),
        300.,
        -20.,
    );
    assert_eq!(last_direction.get(), -1, "wheel toward the leading edge");
    assert_eq!(scene.outer.user_scroll_direction_sign(), 0);
}

#[test]
fn adding_an_inner_wrapper_during_an_active_drag_releases_the_old_viewport() {
    use incular_config::EdgeInsets;
    use incular_widgets::Padding;
    use std::{cell::Cell, rc::Rc};

    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let wrapped = Rc::new(Cell::new(0_u64));
    let body = Widget::stateful_builder(wrapped.clone(), {
        let (wrapped, inner) = (wrapped.clone(), inner.clone());
        move |_| {
            let list: Widget = ListView::new([Widget::box_(Size::new(800., 1_000.), Color::WHITE)])
                .controller(inner.clone())
                .into();
            if wrapped.get() == 1 {
                Padding::new(EdgeInsets::ZERO, list).into()
            } else {
                list
            }
        }
    });
    let mut runtime = Runtime::new(tree(&outer, body, 150., None)).unwrap();
    let start = Instant::now();
    let time = |ms| start + Duration::from_millis(ms);
    let constraints = Constraints::tight(SIZE);
    runtime.run_frame_at(constraints, time(0)).unwrap();
    pointer(&mut runtime, time(10), PointerPhase::Down, 300.);
    runtime.run_frame_at(constraints, time(10)).unwrap();
    pointer(&mut runtime, time(26), PointerPhase::Move, 350.);
    runtime.run_frame_at(constraints, time(26)).unwrap();
    assert!(
        inner.is_scrolling(),
        "the wrapper is inserted during the drag"
    );

    wrapped.set(1);
    runtime.run_frame_at(constraints, time(42)).unwrap();
    assert!(inner.has_clients(), "the relocated list remains attached");
    let coordinator = outer.nested_outer_coordinator().unwrap();
    assert_eq!(coordinator.inner().as_ref(), Some(&inner));
    assert!(!inner.is_scrolling(), "the old viewport releases the drag");
    pointer(&mut runtime, time(58), PointerPhase::Up, 350.);
    runtime.run_frame_at(constraints, time(58)).unwrap();

    pointer(&mut runtime, time(74), PointerPhase::Down, 330.);
    pointer(&mut runtime, time(90), PointerPhase::Move, 280.);
    runtime.run_frame_at(constraints, time(90)).unwrap();
    assert_eq!((outer.offset(), inner.offset()), (50., 0.));
    pointer(&mut runtime, time(590), PointerPhase::Up, 280.);
    runtime.run_frame_at(constraints, time(590)).unwrap();
}

#[test]
fn a_nested_header_that_resizes_mid_fling_keeps_the_outer_position_in_range() {
    use incular_scroll::{ScrollNotificationType, ScrollPhysics};
    use incular_widgets::{
        CustomScrollView, NotificationListener, SliverList, SliverOverlapAbsorber,
        SliverOverlapHandle, SliverOverlapInjector, SliverResizingHeader,
    };
    use std::{cell::Cell, rc::Rc};

    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let direction = Rc::new(Cell::new(0_u64));
    let handle = SliverOverlapHandle::new();
    let body = CustomScrollView::new([
        Box::new(SliverOverlapInjector::with_handle(handle.clone())) as Box<dyn Sliver>,
        Box::new(SliverList::builder(40, |_| {
            Widget::box_(Size::new(800., 56.), Color::WHITE)
        })),
    ])
    .controller(inner.clone())
    .physics(ScrollPhysics::clamping());
    let nested = Widget::stateful_builder(direction.clone(), {
        let outer = outer.clone();
        let direction = direction.clone();
        let body: Widget = body.into();
        move |_| {
            let extent = if direction.get() == 1 { 80. } else { 340. };
            let header = SliverResizingHeader::new(
                56.,
                extent,
                Widget::box_(Size::new(800., extent), Color::BLACK).with_key(HEADER),
            );
            let absorber = SliverOverlapAbsorber::new(header).with_handle(handle.clone());
            NestedScrollView::new([Box::new(absorber) as Box<dyn Sliver>], body.clone())
                .controller(outer.clone())
                .physics(ScrollPhysics::clamping())
                .into()
        }
    });
    let listener = NotificationListener::new(nested).on_notification({
        let direction = direction.clone();
        move |notification| {
            if notification.kind == ScrollNotificationType::UserScroll && notification.delta != 0. {
                direction.set(u64::from(notification.delta > 0.));
            }
            false
        }
    });
    let runtime = Runtime::new(Directionality::new(TextDirection::Ltr, listener).into()).unwrap();
    let mut scene = BounceScene {
        runtime,
        outer,
        inner,
        start: Instant::now(),
    };
    scene.frame(0);
    let initial_max = scene.outer.max_offset();
    for (ms, y, delta, expected_direction) in [(10, 300., -400., 1), (1_000, 300., 400., 0)] {
        let released = scene.fling(scene.start + Duration::from_millis(ms), y, delta, 3_000.);
        assert!(
            scene.outer.is_scrolling() || scene.inner.is_scrolling(),
            "direction {expected_direction} must launch a live scroll activity"
        );
        scene.frame_at(released);
        scene.frame_at(released + Duration::from_millis(500));
        assert_eq!(direction.get(), expected_direction);
        let outer = &scene.outer;
        assert!((outer.min_offset()..=outer.max_offset()).contains(&outer.offset()));
        if expected_direction == 1 {
            assert!(outer.max_offset() < initial_max, "the real header shrank");
        } else {
            assert_eq!(outer.max_offset(), initial_max, "the real header expanded");
        }
    }
}

#[test]
fn a_nested_viewport_layout_at_zero_area_keeps_exactly_zero_size() {
    use incular_widgets::{Center, SizedBox};

    let outer = ScrollController::new();
    let header = Widget::box_(Size::new(20., 20.), Color::BLACK);
    let body = Widget::box_(Size::new(20., 20.), Color::WHITE);
    let view = NestedScrollView::new([], body)
        .header_sliver_builder(move |_, _| {
            vec![Box::new(SliverToBoxAdapter::new(header.clone())) as Box<dyn Sliver>]
        })
        .controller(outer.clone());
    let fixed = SizedBox::new()
        .width(0.)
        .height(0.)
        .child(Widget::from(view).with_key(VIEW));
    let widget = Directionality::new(TextDirection::Ltr, Center::new(fixed));
    let mut runtime = Runtime::new(widget.into()).unwrap();
    runtime
        .run_frame_at(Constraints::tight(SIZE), Instant::now())
        .unwrap();
    let tree = runtime.tree();
    let element = tree
        .element_with_key(&VIEW)
        .expect("nested view is mounted");
    let bounds = tree
        .element_bounds(element)
        .expect("nested view is laid out");
    assert_eq!(bounds.size, Size::ZERO);
    assert_eq!(outer.offset(), 0.);
}

#[test]
fn empty_and_zero_extent_headers_let_only_a_long_body_drag() {
    use SliverHeaderScrollBehavior::{Floating, FloatingPinned, Pinned, Scroll};
    use incular_config::TargetPlatform::{Android, Fuchsia, Ios, Linux, MacOs, Windows};
    use incular_widgets::{
        CustomScrollView, ScrollBehavior, ScrollConfiguration, SizedBox,
        SliverHeaderScrollBehavior, SliverList, SliverOverlapAbsorber, SliverResizingHeader,
    };

    for platform in [Android, Fuchsia, Ios, Linux, MacOs, Windows] {
        for (rows, can_drag) in [(10, false), (100, true)] {
            for (mode, overlap) in std::iter::once((None, false)).chain(
                [Scroll, Pinned, Floating, FloatingPinned]
                    .into_iter()
                    .flat_map(|mode| [(Some(mode), false), (Some(mode), true)]),
            ) {
                let headers: Vec<Box<dyn Sliver>> = mode
                    .map(|mode| {
                        let header = SliverResizingHeader::new(0., 0., SizedBox::shrink())
                            .scroll_behavior(mode);
                        if overlap {
                            Box::new(SliverOverlapAbsorber::new(header)) as Box<dyn Sliver>
                        } else {
                            Box::new(header) as Box<dyn Sliver>
                        }
                    })
                    .into_iter()
                    .collect();
                let outer = ScrollController::new();
                let inner = ScrollController::new().with_nested_scope_participation(true);
                let body = CustomScrollView::new([Box::new(SliverList::builder(rows, |_| {
                    Widget::box_(Size::new(800., 20.), Color::WHITE)
                })) as Box<dyn Sliver>])
                .controller(inner.clone());
                let view = NestedScrollView::new(headers, body).controller(outer.clone());
                let config = ScrollConfiguration::new(view)
                    .behavior(ScrollBehavior::new().platform(platform).scrollbars(false));
                let mut runtime =
                    Runtime::new(Directionality::new(TextDirection::Ltr, config).into()).unwrap();
                let constraints = Constraints::tight(SIZE);
                let start = Instant::now();
                let time = |ms| start + Duration::from_millis(ms);
                runtime.run_frame_at(constraints, time(0)).unwrap();
                assert_eq!(outer.max_offset(), 0.);
                pointer(&mut runtime, time(10), PointerPhase::Down, 300.);
                pointer(&mut runtime, time(26), PointerPhase::Move, 280.);
                runtime.run_frame_at(constraints, time(26)).unwrap();
                pointer(&mut runtime, time(526), PointerPhase::Up, 280.);
                for ms in [526, 1_526, 2_526] {
                    runtime.run_frame_at(constraints, time(ms)).unwrap();
                }
                assert_eq!(
                    inner.offset() > 0. || outer.offset() > 0.,
                    can_drag,
                    "{platform:?} rows {rows} mode {mode:?} overlap {overlap}",
                );
            }
        }
    }
}

#[test]
fn nested_user_direction_bubbles_from_the_body_until_a_fling_or_drag_stops() {
    use incular_config::EdgeInsets;
    use incular_scroll::ScrollNotificationType::UserScroll;
    use incular_widgets::NotificationListener;
    use std::{cell::RefCell, rc::Rc};

    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let directions = Rc::new(RefCell::new(Vec::new()));
    let row_key = |i| Key::Value(20_000 + i as u64);
    let body = ListView::builder(30, move |i| {
        Widget::box_(Size::new(780., 50.), Color::BLACK).with_key(row_key(i))
    })
    .padding(EdgeInsets::all(8.))
    .item_extent(50.)
    .controller(inner.clone());
    let listener = NotificationListener::new(tree(&outer, body.into(), 250., None))
        .on_notification({
            let directions = directions.clone();
            move |notification| {
                if notification.kind != UserScroll {
                    return false;
                }
                if notification.depth == 1 {
                    directions.borrow_mut().push(if notification.delta == 0. {
                        0
                    } else if notification.delta > 0. {
                        1
                    } else {
                        -1
                    });
                }
                true
            }
        });
    let mut scene = BounceScene {
        runtime: Runtime::new(listener.into()).unwrap(),
        outer,
        inner,
        start: Instant::now(),
    };
    scene.frame(0);
    let first = scene.bounds(&row_key(3)).unwrap();
    let first_y = first.origin.y + first.size.height / 2.;
    let released = scene.fling(
        scene.start + Duration::from_millis(10),
        first_y,
        -250.,
        10_000.,
    );
    assert_eq!(*directions.borrow(), [1]);
    for frame in 0..=180 {
        scene.frame_at(released + Duration::from_millis(frame * 16));
        if !scene.inner.is_scrolling() && !scene.outer.is_scrolling() {
            break;
        }
    }
    assert_eq!(*directions.borrow(), [1, 0]);

    directions.borrow_mut().clear();
    let last = scene.bounds(&row_key(29)).unwrap();
    let last_y = last.origin.y + last.size.height / 2.;
    assert!((0. ..SIZE.height).contains(&last_y));
    scene.touch(3_000, PointerPhase::Down, last_y);
    scene.touch(3_016, PointerPhase::Move, last_y + 20.);
    scene.touch(3_516, PointerPhase::Up, last_y + 20.);
    scene.frame(3_516);
    assert_eq!(*directions.borrow(), [-1, 0]);
}

fn nested_tappable_fling_scene() -> (BounceScene, std::rc::Rc<std::cell::RefCell<Vec<usize>>>) {
    use incular_scroll::ScrollPhysics;
    use incular_widgets::{GestureDetector, SliverOverlapAbsorber};
    use std::{cell::RefCell, rc::Rc};

    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let taps = Rc::new(RefCell::new(Vec::new()));
    let body = ListView::builder(15, {
        let taps = taps.clone();
        move |i| {
            let taps = taps.clone();
            Widget::from(
                GestureDetector::new(Widget::box_(Size::new(800., 56.), Color::WHITE))
                    .on_tap(move || taps.borrow_mut().push(i)),
            )
            .with_key(Key::Value(21_000 + i as u64))
        }
    })
    .item_extent(56.)
    .controller(inner.clone())
    .physics(ScrollPhysics::clamping().bouncing());
    let headers: Vec<Box<dyn Sliver>> = vec![
        Box::new(SliverToBoxAdapter::new(Widget::box_(
            Size::new(800., 300.),
            Color::BLACK,
        ))),
        Box::new(SliverOverlapAbsorber::new(SliverToBoxAdapter::new(
            Widget::box_(Size::new(800., 64.), Color::BLACK),
        ))),
    ];
    let view = NestedScrollView::new(headers, body)
        .controller(outer.clone())
        .physics(ScrollPhysics::clamping().bouncing());
    let runtime = Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
    let mut scene = BounceScene {
        runtime,
        outer,
        inner,
        start: Instant::now(),
    };
    scene.frame(0);
    (scene, taps)
}

fn tap_nested_row(scene: &mut BounceScene, at: Instant, row: u64) {
    let bounds = scene.bounds(&Key::Value(21_000 + row)).unwrap();
    let center = bounds.origin.y + bounds.size.height / 2.;
    assert!((0. ..SIZE.height).contains(&center), "row {row} y={center}");
    pointer(&mut scene.runtime, at, PointerPhase::Down, center);
    pointer(
        &mut scene.runtime,
        at + Duration::from_millis(1),
        PointerPhase::Up,
        center,
    );
}

#[test]
fn a_child_can_receive_taps_while_the_nested_body_springs_from_leading_overscroll() {
    let (mut scene, taps) = nested_tappable_fling_scene();
    let end = scene.fling(scene.start + Duration::from_millis(10), 482., 200., 2_000.);
    for i in 0..5 {
        scene.frame_at(end + Duration::from_millis(i * 16));
    }
    assert!(scene.inner.offset() < 0.);
    tap_nested_row(&mut scene, end + Duration::from_millis(80), 0);
    assert_eq!(*taps.borrow(), [0]);
    scene.frame_at(end + Duration::from_millis(96));
    tap_nested_row(&mut scene, end + Duration::from_millis(104), 1);
    assert_eq!(*taps.borrow(), [0, 1]);

    for i in 7..=160 {
        scene.frame_at(end + Duration::from_millis(i * 16));
        if !scene.inner.is_scrolling() {
            break;
        }
    }
    assert_eq!(scene.inner.offset(), 0.);
    tap_nested_row(&mut scene, end + Duration::from_millis(2_600), 0);
    assert_eq!(*taps.borrow(), [0, 1, 0]);
}

#[test]
fn an_in_range_nested_fling_uses_the_first_tap_to_stop_then_allows_the_next_tap() {
    let (mut scene, taps) = nested_tappable_fling_scene();
    let first = scene.fling(scene.start + Duration::from_millis(10), 482., -200., 2_000.);
    for i in 0..3 {
        scene.frame_at(first + Duration::from_millis(i * 16));
    }
    let outer = scene.outer.offset();
    assert!(outer > 0. && outer < scene.outer.max_offset());
    tap_nested_row(&mut scene, first + Duration::from_millis(48), 2);
    assert!(taps.borrow().is_empty());
    scene.frame_at(first + Duration::from_millis(64));
    assert_eq!(scene.outer.offset(), outer);
    tap_nested_row(&mut scene, first + Duration::from_millis(72), 2);
    assert_eq!(*taps.borrow(), [2]);
    scene.frame_at(first + Duration::from_millis(88));
    tap_nested_row(&mut scene, first + Duration::from_millis(96), 2);
    assert_eq!(*taps.borrow(), [2, 2]);

    let second = scene.fling(first + Duration::from_millis(120), 482., -200., 2_000.);
    for i in 0..3 {
        scene.frame_at(second + Duration::from_millis(i * 16));
    }
    assert_eq!(scene.outer.offset(), scene.outer.max_offset());
    let inner = scene.inner.offset();
    assert!(inner > 0. && inner < scene.inner.max_offset());
    tap_nested_row(&mut scene, second + Duration::from_millis(48), 10);
    assert_eq!(*taps.borrow(), [2, 2]);
    scene.frame_at(second + Duration::from_millis(64));
    assert_eq!(scene.inner.offset(), inner);
    tap_nested_row(&mut scene, second + Duration::from_millis(72), 10);
    assert_eq!(*taps.borrow(), [2, 2, 10]);
}

#[test]
fn a_child_keeps_receiving_taps_while_a_nested_end_spring_recedes() {
    let (mut scene, taps) = nested_tappable_fling_scene();
    let end = scene.fling(
        scene.start + Duration::from_millis(10),
        482.,
        -2_000.,
        2_000.,
    );
    for i in 0..10 {
        scene.frame_at(end + Duration::from_millis(i * 16));
    }
    assert_eq!(scene.outer.offset(), scene.outer.max_offset());
    let mut previous = scene.inner.offset();
    assert!(previous > scene.inner.max_offset());
    tap_nested_row(&mut scene, end + Duration::from_millis(160), 14);
    assert_eq!(*taps.borrow(), [14]);

    for i in 0..5 {
        let elapsed = 176 + i * 48;
        scene.frame_at(end + Duration::from_millis(elapsed));
        scene.frame_at(end + Duration::from_millis(elapsed + 16));
        tap_nested_row(&mut scene, end + Duration::from_millis(elapsed + 24), 14);
        assert_eq!(taps.borrow().len(), i as usize + 2);
        assert!(
            scene.inner.offset() < previous,
            "the end spring is settling"
        );
        previous = scene.inner.offset();
    }
    for i in 26..=180 {
        scene.frame_at(end + Duration::from_millis(i * 16));
        if !scene.inner.is_scrolling() {
            break;
        }
    }
    assert_eq!(scene.inner.offset(), scene.inner.max_offset());
    tap_nested_row(&mut scene, end + Duration::from_millis(2_900), 14);
    assert_eq!(*taps.borrow(), vec![14; 7]);
}

fn mounted_nested_bodies() -> (
    Runtime,
    ScrollController,
    [ScrollController; 2],
    ScrollController,
    Instant,
) {
    use incular_widgets::{Expanded, Row, SizedBox};

    let outer = ScrollController::new();
    let left = ScrollController::new().with_nested_scope_participation(true);
    let right = ScrollController::new().with_nested_scope_participation(true);
    let embedded = ScrollController::new();
    let left_body = ListView::new([
        Widget::from(
            SizedBox::new().height(180.).child(
                ListView::new([Widget::box_(Size::new(400., 600.), Color::BLACK)])
                    .controller(embedded.clone()),
            ),
        ),
        Widget::box_(Size::new(400., 1200.), Color::WHITE),
    ])
    .controller(left.clone());
    let right_body = ListView::new([Widget::box_(Size::new(400., 1600.), Color::WHITE)])
        .controller(right.clone());
    let body = Row::new([
        Widget::from(Expanded::new(left_body)),
        Widget::from(Expanded::new(right_body)),
    ]);
    let mut runtime = Runtime::new(tree(&outer, body.into(), 120., None)).unwrap();
    let start = Instant::now();
    runtime
        .run_frame_at(Constraints::tight(SIZE), start)
        .unwrap();
    assert!(left.has_clients() && right.has_clients() && embedded.has_clients());
    (runtime, outer, [left, right], embedded, start)
}

#[test]
fn an_outer_jump_resets_every_mounted_inner_position() {
    let (_runtime, outer, [left, right], embedded, _start) = mounted_nested_bodies();
    assert!(left.apply_layout_correction_by(70.));
    assert!(right.apply_layout_correction_by(140.));
    assert!(embedded.apply_layout_correction_by(45.));
    assert_eq!(
        (left.offset(), right.offset(), embedded.offset()),
        (70., 140., 45.)
    );

    assert!(outer.jump_to(60.));
    assert_eq!(
        (outer.offset(), left.offset(), right.offset()),
        (60., 0., 0.)
    );
    assert_eq!(
        embedded.offset(),
        45.,
        "not a primary position of the outer view"
    );
}

#[test]
fn outer_animation_finishes_after_every_mounted_primary_body_reaches_its_minimum() {
    let (mut runtime, outer, [left, right], embedded, start) = mounted_nested_bodies();
    let time = |ms| start + Duration::from_millis(ms);
    let constraints = Constraints::tight(SIZE);
    assert!(outer.jump_to(60.));
    runtime.run_frame_at(constraints, time(16)).unwrap();
    assert!(left.apply_layout_correction_by(70.));
    assert!(right.apply_layout_correction_by(140.));
    assert!(embedded.apply_layout_correction_by(45.));

    let request = outer.animate_to_completion(
        120.,
        Duration::from_millis(100),
        incular_animation::Curve::Linear,
    );
    runtime.run_frame_at(constraints, time(32)).unwrap();
    runtime.run_frame_at(constraints, time(82)).unwrap();
    assert!(!request.is_complete());
    assert_eq!(
        (outer.offset(), left.offset(), right.offset()),
        (90., 35., 70.)
    );

    runtime.run_frame_at(constraints, time(132)).unwrap();
    assert!(request.is_complete());
    assert_eq!(
        (outer.offset(), left.offset(), right.offset()),
        (120., 0., 0.)
    );
    assert_eq!(embedded.offset(), 45.);

    // When the outer position is already at the target, completion still
    // belongs to the bodies that have not reached their minima yet.
    assert!(left.apply_layout_correction_by(45.));
    assert!(right.apply_layout_correction_by(75.));
    let request = outer.animate_to_completion(
        120.,
        Duration::from_millis(100),
        incular_animation::Curve::Linear,
    );
    assert!(!request.is_complete());
    runtime.run_frame_at(constraints, time(148)).unwrap();
    runtime.run_frame_at(constraints, time(198)).unwrap();
    assert!(!request.is_complete());
    assert_eq!(
        (outer.offset(), left.offset(), right.offset()),
        (120., 22.5, 37.5)
    );
    runtime.run_frame_at(constraints, time(248)).unwrap();
    assert!(request.is_complete());
    assert_eq!((left.offset(), right.offset()), (0., 0.));
}

#[test]
fn nested_controller_jumps_produce_the_same_mapped_positions_from_all_initial_pairs() {
    for (outer_seed, inner_seed) in [(0., 0.), (0., 10.), (10., 0.), (10., 10.)] {
        let build = || {
            let outer = ScrollController::new();
            let inner = ScrollController::new().with_nested_scope_participation(true);
            let body = ListView::new([Widget::box_(Size::new(800., 1000.), Color::WHITE)])
                .controller(inner.clone());
            let mut runtime = Runtime::new(tree(&outer, body.into(), 250., None)).unwrap();
            runtime
                .run_frame_at(Constraints::tight(SIZE), Instant::now())
                .unwrap();
            outer.apply_layout_correction_by(outer_seed);
            inner.apply_layout_correction_by(inner_seed);
            assert_eq!((outer.offset(), inner.offset()), (outer_seed, inner_seed));
            (runtime, outer, inner)
        };

        let (_runtime, outer, inner) = build();
        assert!(inner.jump_to(100.));
        assert_eq!((outer.offset(), inner.offset()), (250., 100.));
        assert!(inner.jump_to(0.));
        assert_eq!((outer.offset(), inner.offset()), (250., 0.));

        let (_runtime, outer, inner) = build();
        assert!(outer.jump_to(100.));
        assert_eq!((outer.offset(), inner.offset()), (100., 0.));
        assert!(outer.jump_to(0.));
        assert_eq!((outer.offset(), inner.offset()), (0., 0.));
    }
}

#[test]
fn the_explicit_outer_handle_is_the_retained_nested_position_after_a_header_drag() {
    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let body = ListView::new([Widget::box_(Size::new(800., 1000.), Color::WHITE)])
        .controller(inner.clone());
    let mut runtime = Runtime::new(tree(&outer, body.into(), 250., None)).unwrap();
    let start = Instant::now();
    let constraints = Constraints::tight(SIZE);
    runtime.run_frame_at(constraints, start).unwrap();

    pointer(
        &mut runtime,
        start + Duration::from_millis(10),
        PointerPhase::Down,
        100.,
    );
    pointer(
        &mut runtime,
        start + Duration::from_millis(26),
        PointerPhase::Move,
        0.,
    );
    runtime
        .run_frame_at(constraints, start + Duration::from_millis(26))
        .unwrap();
    assert_eq!((outer.offset(), inner.offset()), (100., 0.));
    let scope = outer
        .nested_outer_coordinator()
        .expect("mounted nested view");
    let mounted = scope.outer().expect("retained outer position");
    assert_eq!(mounted, outer);
    assert_eq!(mounted.offset(), 100.);
    pointer(
        &mut runtime,
        start + Duration::from_millis(526),
        PointerPhase::Up,
        0.,
    );
}

#[test]
fn fractional_floating_header_drag_before_fling_preserves_finite_scroll_extents() {
    use incular_config::EdgeInsets;
    use incular_scroll::ScrollPhysics;

    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let row_key = |i| Key::Value(22_000 + i as u64);
    let body = ListView::builder(30, move |i| {
        Widget::box_(Size::new(784., 48.), Color::WHITE).with_key(row_key(i))
    })
    .item_extent(48.)
    .padding(EdgeInsets::all(8.))
    .controller(inner.clone())
    .physics(ScrollPhysics::clamping().bouncing());
    let header: Box<dyn Sliver> = Box::new(SliverToBoxAdapter::new(
        Widget::box_(Size::new(800., 250.), Color::BLACK).with_key(HEADER),
    ));
    let view = NestedScrollView::new([header], body)
        .controller(outer.clone())
        .float_header_slivers(true);
    let mut scene = BounceScene {
        runtime: Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap(),
        outer,
        inner,
        start: Instant::now(),
    };
    scene.frame(0);
    let center_y = |scene: &BounceScene, i| {
        let bounds = scene.bounds(&row_key(i)).expect("row is materialized");
        bounds.origin.y + bounds.size.height / 2.
    };
    let first_y = center_y(&scene, 3);
    let end = scene.fling(
        scene.start + Duration::from_millis(10),
        first_y,
        -250.,
        10_000.,
    );
    for i in 0..=180 {
        scene.frame_at(end + Duration::from_millis(i * 16));
        if !scene.outer.is_scrolling() && !scene.inner.is_scrolling() {
            break;
        }
    }
    assert_eq!(scene.outer.offset(), 250.);
    assert_eq!(scene.inner.offset(), scene.inner.max_offset());

    let last_y = center_y(&scene, 29);
    let delta = (250.0_f64 - 133.7981622869321) as f32;
    scene.touch(3000, PointerPhase::Down, last_y);
    scene.touch(3016, PointerPhase::Move, last_y + delta);
    scene.touch(3516, PointerPhase::Up, last_y + delta);
    scene.frame(3516);
    assert!((scene.outer.offset() - 133.79816).abs() < 0.0001);

    let item_y = center_y(&scene, 25);
    let end = scene.fling(
        scene.start + Duration::from_millis(3600),
        item_y,
        -50.,
        4000.,
    );
    for i in 0..=180 {
        scene.frame_at(end + Duration::from_millis(i * 16));
        assert!(scene.outer.offset().is_finite() && scene.inner.offset().is_finite());
        if !scene.outer.is_scrolling() && !scene.inner.is_scrolling() {
            break;
        }
    }
    for position in [&scene.outer, &scene.inner] {
        assert!((position.min_offset()..=position.max_offset()).contains(&position.offset()));
    }
}

#[test]
fn a_leading_overscroll_fling_recovers_without_moving_the_outer_header() {
    use incular_scroll::ScrollPhysics;
    use incular_widgets::{SingleChildScrollView, SliverOverlapAbsorber};
    use std::{cell::Cell, rc::Rc};

    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let headers: Vec<Box<dyn Sliver>> = vec![
        Box::new(SliverToBoxAdapter::new(Widget::box_(
            Size::new(800., 300.),
            Color::WHITE,
        ))),
        Box::new(SliverOverlapAbsorber::new(SliverToBoxAdapter::new(
            Widget::box_(Size::new(800., 64.), Color::BLACK),
        ))),
    ];
    let bouncing = ScrollPhysics::clamping().bouncing();
    let body = SingleChildScrollView::new(Widget::box_(Size::new(800., 800.), Color::BLACK))
        .controller(inner.clone())
        .physics(bouncing);
    let view = NestedScrollView::new(headers, body)
        .controller(outer.clone())
        .physics(bouncing);
    let mut scene = BounceScene {
        runtime: Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap(),
        outer,
        inner,
        start: Instant::now(),
    };
    let outer_updates = Rc::new(Cell::new(0));
    let count = outer_updates.clone();
    let _listener = scene
        .outer
        .add_position_listener(move || count.set(count.get() + 1));
    scene.frame(0);

    scene.touch(10, PointerPhase::Down, 482.);
    scene.touch(18, PointerPhase::Move, 502.);
    scene.touch(26, PointerPhase::Move, 2_482.);
    scene.touch(526, PointerPhase::Up, 2_482.);
    assert_eq!(scene.outer.offset(), 0.);
    assert!(
        (scene.inner.offset() - -1_974.086_2).abs() < 0.01,
        "initial displacement {}",
        scene.inner.offset()
    );

    let end = scene.fling(
        scene.start + Duration::from_millis(542),
        482.,
        -600.,
        2_000.,
    );
    let release_offset = scene.inner.offset();
    assert!(
        (release_offset - -1_374.086_2).abs() < 0.01,
        "release offset {release_offset}"
    );
    scene.frame_at(end + Duration::from_micros(16_666));
    assert_eq!(scene.inner.offset(), release_offset);
    let mut previous = release_offset;
    for step in 2..=100 {
        scene.frame_at(end + Duration::from_micros(16_666 * step));
        let current = scene.inner.offset();
        assert!(current >= previous, "{current} < {previous}");
        assert_eq!(scene.outer.offset(), 0.);
        if current == 0. {
            break;
        }
        previous = current;
    }
    assert_eq!((scene.outer.offset(), scene.inner.offset()), (0., 0.));
    scene.frame_at(end + Duration::from_secs(3));
    assert_eq!((scene.outer.offset(), scene.inner.offset()), (0., 0.));
    assert_eq!(outer_updates.get(), 0);
}

#[test]
fn a_zero_velocity_release_or_tap_returns_the_last_nested_row_to_585_pixels() {
    use incular_config::TargetPlatform::Ios;
    use incular_widgets::{ScrollBehavior, ScrollConfiguration, SliverResizingHeader};

    let row_key = |i| Key::Value(23_000 + i as u64);
    let center_y = |scene: &BounceScene, i| {
        let rect = scene.bounds(&row_key(i)).expect("row must be visible");
        rect.origin.y + rect.size.height / 2.
    };
    for tap_instead_of_hold in [false, true] {
        let outer = ScrollController::new();
        let inner = ScrollController::new().with_nested_scope_participation(true);
        let body = ListView::builder(50, move |index| {
            Widget::box_(Size::new(800., 30.), Color::WHITE).with_key(row_key(index))
        })
        .item_extent(30.)
        .controller(inner.clone());
        let view = NestedScrollView::new(
            [Box::new(SliverResizingHeader::new(
                56.,
                200.,
                Widget::box_(Size::new(800., 200.), Color::BLACK),
            )) as Box<dyn Sliver>],
            body,
        )
        .controller(outer.clone());
        let config = ScrollConfiguration::new(view)
            .behavior(ScrollBehavior::new().platform(Ios).scrollbars(false));
        let mut scene = BounceScene {
            runtime: Runtime::new(Directionality::new(TextDirection::Ltr, config).into()).unwrap(),
            outer,
            inner,
            start: Instant::now(),
        };
        scene.frame(0);
        assert!(scene.bounds(&row_key(49)).is_none());

        let first = center_y(&scene, 3);
        let end = scene.fling(
            scene.start + Duration::from_millis(10),
            first,
            -50.,
            10_000.,
        );
        for i in 0..=160 {
            scene.frame_at(end + Duration::from_millis(i * 16));
            if !scene.inner.is_scrolling() && !scene.outer.is_scrolling() {
                break;
            }
        }
        assert_eq!(center_y(&scene, 49), 585.);

        let end = if tap_instead_of_hold {
            let item = center_y(&scene, 48);
            let end = scene.fling(
                scene.start + Duration::from_millis(2800),
                item,
                -50.,
                10_000.,
            );
            scene.frame_at(end);
            assert!(scene.inner.offset() > scene.inner.max_offset());
            let last = center_y(&scene, 49);
            pointer(
                &mut scene.runtime,
                end + Duration::from_millis(8),
                PointerPhase::Down,
                last,
            );
            pointer(
                &mut scene.runtime,
                end + Duration::from_millis(9),
                PointerPhase::Up,
                last,
            );
            end + Duration::from_millis(9)
        } else {
            let last = center_y(&scene, 49);
            scene.touch(2800, PointerPhase::Down, last);
            scene.touch(2816, PointerPhase::Move, last - 50.);
            scene.touch(3316, PointerPhase::Up, last - 50.);
            scene.start + Duration::from_millis(3316)
        };
        scene.frame_at(end);
        assert!((0. ..SIZE.height).contains(&center_y(&scene, 49)));
        for i in 1..=160 {
            scene.frame_at(end + Duration::from_millis(i * 16));
            if !scene.inner.is_scrolling() && !scene.outer.is_scrolling() {
                break;
            }
        }
        assert_eq!(center_y(&scene, 49), 585.);
    }
}

#[test]
fn reversing_five_pixels_of_nested_overscroll_routes_the_exact_remaining_delta() {
    use incular_config::TargetPlatform::{Ios, MacOs};
    use incular_widgets::{ScrollBehavior, ScrollConfiguration};

    for platform in [Ios, MacOs] {
        let outer = ScrollController::new();
        let inner = ScrollController::new().with_nested_scope_participation(true);
        let header: Box<dyn Sliver> = Box::new(SliverToBoxAdapter::new(Widget::box_(
            Size::new(800., 200.),
            Color::BLACK,
        )));
        let body = ListView::builder(30, |_| Widget::box_(Size::new(800., 100.), Color::WHITE))
            .item_extent(100.)
            .controller(inner.clone());
        let view = NestedScrollView::new([header], body).controller(outer.clone());
        let config = ScrollConfiguration::new(view)
            .behavior(ScrollBehavior::new().platform(platform).scrollbars(false));
        let mut scene = BounceScene {
            runtime: Runtime::new(Directionality::new(TextDirection::Ltr, config).into()).unwrap(),
            outer,
            inner,
            start: Instant::now(),
        };
        scene.frame(0);
        assert_eq!(scene.outer.max_offset(), 200.);
        scene.touch(10, PointerPhase::Down, 350.);
        scene.touch(18, PointerPhase::Move, 355.);
        scene.frame(18);
        assert_eq!(
            (scene.outer.offset(), scene.inner.offset()),
            (0., -5.),
            "{platform:?}"
        );
        scene.touch(26, PointerPhase::Move, -145.);
        scene.frame(26);
        assert_eq!(
            (scene.outer.offset(), scene.inner.offset()),
            (200., 295.),
            "{platform:?}"
        );
        scene.touch(526, PointerPhase::Up, -145.);
    }
}

struct RecordedHeader {
    header: Box<dyn Sliver>,
    sample: FloatingHeaderSample,
    origin: Option<std::rc::Rc<std::cell::Cell<f32>>>,
}

impl Sliver for RecordedHeader {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.header.build(controller)
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: incular_config::Axis,
        reverse: bool,
    ) -> Box<dyn incular_widgets::internal::RenderSliver> {
        Box::new(RecordHeaderLayout {
            sliver: self.header.create_render_sliver(controller, axis, reverse),
            sample: self.sample.clone(),
            origin: self.origin.clone(),
        })
    }
}

struct RecordHeaderLayout {
    sliver: Box<dyn incular_widgets::internal::RenderSliver>,
    sample: FloatingHeaderSample,
    origin: Option<std::rc::Rc<std::cell::Cell<f32>>>,
}

impl incular_widgets::internal::RenderSliver for RecordHeaderLayout {
    fn perform_layout(
        &mut self,
        constraints: incular_widgets::SliverConstraints,
    ) -> incular_widgets::internal::SliverLayout {
        let layout = self.sliver.perform_layout(constraints);
        self.sample
            .set((layout.geometry.paint_extent, layout.geometry.visible));
        if let Some(origin) = &self.origin {
            origin.set(layout.geometry.paint_origin);
        }
        layout
    }

    fn scroll_layout_dependency(&self) -> incular_widgets::internal::SliverScrollDependency {
        self.sliver.scroll_layout_dependency()
    }

    fn set_child_extent(
        &mut self,
        id: incular_widgets::internal::SliverChildId,
        extent: f32,
    ) -> bool {
        self.sliver.set_child_extent(id, extent)
    }

    fn revision(&self) -> u64 {
        self.sliver.revision()
    }

    fn tick(&mut self, now: Instant) -> bool {
        self.sliver.tick(now)
    }

    fn is_animating(&self) -> bool {
        self.sliver.is_animating()
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.sliver.set_reduced_motion(reduced);
    }
}

type FloatingHeaderSample = std::rc::Rc<std::cell::Cell<(f32, bool)>>;

fn recorded_nested_header_scene(
    expanded: f32,
    pinned: bool,
    snap: bool,
    nested_float: bool,
) -> (
    BounceScene,
    FloatingHeaderSample,
    incular_widgets::SliverOverlapHandle,
) {
    use incular_widgets::{
        CustomScrollView, SliverFixedExtentList, SliverHeaderScrollBehavior, SliverOverlapAbsorber,
        SliverOverlapInjector, SliverResizingHeader,
    };
    use std::{cell::Cell, rc::Rc};

    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let sample = Rc::new(Cell::new((0., false)));
    let header = RecordedHeader {
        header: Box::new(
            SliverResizingHeader::new(
                56.,
                expanded,
                Widget::box_(Size::new(800., expanded), Color::BLACK).with_key(HEADER),
            )
            .scroll_behavior(if pinned {
                SliverHeaderScrollBehavior::FloatingPinned
            } else {
                SliverHeaderScrollBehavior::Floating
            })
            .snap(snap)
            .snap_duration(Duration::from_millis(200))
            .snap_curve(incular_animation::Curve::EaseOut),
        ),
        sample: sample.clone(),
        origin: None,
    };
    let header = SliverOverlapAbsorber::new(header);
    let overlap = header.handle();
    let body = CustomScrollView::new([
        Box::new(SliverOverlapInjector::with_handle(overlap.clone())) as Box<dyn Sliver>,
        Box::new(SliverFixedExtentList::new(30, 50., |index| {
            Widget::box_(Size::new(800., 50.), Color::WHITE)
                .with_key(Key::Value(24_000 + index as u64))
        })),
    ])
    .controller(inner.clone());
    let view = NestedScrollView::new([Box::new(header) as Box<dyn Sliver>], body)
        .float_header_slivers(nested_float)
        .controller(outer.clone());
    let mut scene = BounceScene {
        runtime: Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap(),
        outer,
        inner,
        start: Instant::now(),
    };
    scene.frame(0);
    (scene, sample, overlap)
}

#[test]
fn floating_nested_header_paint_tracks_touch_and_wheel_before_returning_body_remainder() {
    for (expanded, pinned, via_wheel) in [
        (56., false, false),
        (200., false, false),
        (56., false, true),
        (200., false, true),
        (200., true, false),
        (56., true, false),
        (56., true, true),
        (200., true, true),
    ] {
        let (mut scene, sample, overlap) =
            recorded_nested_header_scene(expanded, pinned, false, true);
        let context = (expanded, pinned, via_wheel);
        let row5 = scene.bounds(&Key::Value(24_005)).unwrap();
        let y = if via_wheel {
            300.
        } else {
            row5.origin.y + row5.size.height / 2.
        };
        assert_eq!(sample.get(), (expanded, true), "{context:?}");
        assert_eq!(scene.bounds(&HEADER).unwrap().size.height, expanded);
        let expected_overlap = if pinned { 56. } else { 0. };
        assert_eq!(overlap.extent(), expected_overlap);

        let shift = |scene: &mut BounceScene, at, delta: f32| {
            if via_wheel {
                wheel(
                    &mut scene.runtime,
                    scene.start + Duration::from_millis(at),
                    y,
                    delta,
                );
                scene.frame(at);
            } else {
                scene.touch(at, PointerPhase::Down, y);
                scene.touch(at + 8, PointerPhase::Move, y - 20. * delta.signum());
                scene.touch(at + 16, PointerPhase::Move, y - delta);
                scene.touch(at + 516, PointerPhase::Up, y - delta);
                scene.frame(at + 516);
            }
        };
        shift(&mut scene, 10, 300.);
        let hidden = if pinned { (56., true) } else { (0., false) };
        assert_eq!(sample.get(), hidden, "{context:?}");
        let body_at_turn = scene.inner.offset();
        let header_range = if pinned { expanded - 56. } else { expanded };
        assert_eq!(
            (scene.outer.offset(), body_at_turn),
            (header_range, 300. - header_range),
            "{context:?}"
        );

        shift(&mut scene, 600, -50.);
        let partial = if pinned {
            (56_f32 + 50.).min(expanded)
        } else {
            50.
        };
        assert_eq!(sample.get(), (partial, true), "{context:?}");
        assert_eq!(
            scene.bounds(&HEADER).unwrap().size.height,
            if pinned { partial } else { 56. }
        );
        assert_eq!(
            scene.inner.offset(),
            body_at_turn - (50. - header_range).max(0.),
            "{context:?}"
        );
        assert_eq!(overlap.extent(), expected_overlap);

        shift(
            &mut scene,
            1200,
            if !pinned && expanded == 200. {
                -200.
            } else {
                -150.
            },
        );
        assert_eq!(sample.get(), (expanded, true), "{context:?}");
        assert_eq!(scene.bounds(&HEADER).unwrap().size.height, expanded);
        assert_eq!(scene.outer.offset(), 0.);
        let returned = if !pinned && expanded == 200. {
            250.
        } else {
            200.
        };
        let inner_remainder = (returned - header_range).max(0.);
        assert_eq!(
            scene.inner.offset(),
            (body_at_turn - inner_remainder).max(0.),
            "{context:?}"
        );
        assert_eq!(overlap.extent(), expected_overlap);
    }
}

#[test]
fn nested_snap_follows_wheel_direction_without_moving_the_outer_offset() {
    let (mut scene, sample, _) = recorded_nested_header_scene(56., false, true, false);
    assert_eq!(sample.get(), (56., true));
    for (t, delta, expected) in [
        (10, 300., (0., false)),
        (400, -30., (56., true)),
        (800, 30., (0., false)),
    ] {
        wheel(
            &mut scene.runtime,
            scene.start + Duration::from_millis(t),
            300.,
            delta,
        );
        for frame in 0..=23 {
            scene.frame(t + frame * 16);
        }
        assert_eq!(sample.get(), expected, "wheel delta {delta}");
        assert_eq!(scene.outer.offset(), 56.);
    }
}

#[test]
fn nested_touch_snap_moves_presentation_but_keeps_the_outer_controller_still() {
    for extent in [56., 200.] {
        let (mut scene, sample, _) = recorded_nested_header_scene(extent, false, true, false);
        let row = scene.bounds(&Key::Value(24_005)).unwrap();
        let y = row.origin.y + row.size.height / 2.;
        let distance = extent + if extent == 56. { 244. } else { 200. };
        scene.touch(10, PointerPhase::Down, y);
        scene.touch(26, PointerPhase::Move, y - distance);
        scene.touch(526, PointerPhase::Up, y - distance);
        scene.frame(526);
        scene.frame(820);
        assert_eq!(sample.get(), (0., false));
        assert_eq!(scene.outer.offset(), extent);

        scene.touch(900, PointerPhase::Down, y);
        scene.touch(916, PointerPhase::Move, y + 100.);
        scene.frame(916);
        assert_eq!(sample.get(), (0., false));
        scene.touch(932, PointerPhase::Move, y + 50.);
        scene.frame(932);
        assert_eq!(sample.get(), (0., false));
        scene.touch(948, PointerPhase::Move, y + 60.);
        scene.touch(1448, PointerPhase::Up, y + 60.);
        scene.frame(1448);
        scene.frame(1498);
        let opening = sample.get().0;
        assert!(
            opening > 10. && opening < extent,
            "{extent} opening {opening}"
        );
        assert_eq!(scene.outer.offset(), extent);
        scene.frame(1548);
        assert!(sample.get().0 > opening);
        scene.frame(1748);
        assert_eq!(sample.get(), (extent, true));
        assert_eq!(scene.outer.offset(), extent);

        scene.touch(1800, PointerPhase::Down, y);
        scene.touch(1816, PointerPhase::Move, y - 10.);
        scene.touch(2316, PointerPhase::Up, y - 10.);
        scene.frame(2316);
        scene.frame(2366);
        let closing = sample.get().0;
        assert!(
            closing > 0. && closing < extent - 10.,
            "{extent} closing {closing}"
        );
        assert_eq!(scene.outer.offset(), extent);
        scene.frame(2416);
        assert!(sample.get().0 < closing);
        scene.frame(2616);
        assert_eq!(sample.get(), (0., false));
        assert_eq!(scene.outer.offset(), extent);
    }
}

#[test]
fn nested_header_can_read_controller_position_while_the_physics_is_rebuilt() {
    use incular_scroll::ScrollPhysics;
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    let revision = Rc::new(Cell::new(0_u64));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let outer = ScrollController::new();
    let widget = Widget::stateful_builder(revision.clone(), {
        let (revision, seen, outer) = (revision.clone(), seen.clone(), outer.clone());
        move |_| {
            let selected = revision.get();
            let (seen, outer_inside_builder) = (seen.clone(), outer.clone());
            NestedScrollView::new([], Widget::box_(Size::ZERO, Color::WHITE))
                .controller(outer.clone())
                .physics(if selected == 0 {
                    ScrollPhysics::clamping()
                } else {
                    ScrollPhysics::clamping().bouncing()
                })
                .header_sliver_builder(move |_, _| {
                    seen.borrow_mut()
                        .push((selected, outer_inside_builder.offset()));
                    vec![Box::new(SliverToBoxAdapter::new(Widget::box_(
                        Size::new(800., 56.),
                        Color::BLACK,
                    ))) as Box<dyn Sliver>]
                })
                .into()
        }
    });
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, widget).into()).unwrap();
    let start = Instant::now();
    let constraints = Constraints::tight(SIZE);
    runtime.run_frame_at(constraints, start).unwrap();
    assert!(seen.borrow().contains(&(0, 0.)));
    assert!(outer.has_clients());
    revision.set(1);
    runtime
        .run_frame_at(constraints, start + Duration::from_millis(16))
        .unwrap();
    assert!(seen.borrow().contains(&(1, 0.)));
    assert!(outer.has_clients());
    assert_eq!(outer.offset(), 0.);
}

#[test]
fn a_pinned_header_inside_the_nested_body_is_painted_below_the_outer_obstruction() {
    use incular_widgets::{
        CustomScrollView, PinnedHeaderSliver, SliverFixedExtentList, SliverOverlapAbsorber,
        SliverOverlapInjector, SliverResizingHeader,
    };
    use std::{cell::Cell, rc::Rc};

    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let header = SliverOverlapAbsorber::new(SliverResizingHeader::new(
        56.,
        56.,
        Widget::box_(Size::new(800., 56.), Color::BLACK),
    ));
    let sample = Rc::new(Cell::new((0., false)));
    let origin = Rc::new(Cell::new(f32::NAN));
    let inner_header = RecordedHeader {
        header: Box::new(PinnedHeaderSliver::new(
            Widget::box_(Size::new(800., 56.), Color::BLACK).with_key(HEADER),
        )),
        sample: sample.clone(),
        origin: Some(origin.clone()),
    };
    let body = CustomScrollView::new([
        Box::new(SliverOverlapInjector::with_handle(header.handle())) as Box<dyn Sliver>,
        Box::new(inner_header),
        Box::new(SliverFixedExtentList::new(30, 50., |index| {
            Widget::box_(Size::new(800., 50.), Color::WHITE)
                .with_key(Key::Value(25_000 + index as u64))
        })),
    ])
    .controller(inner.clone());
    let view = NestedScrollView::new([Box::new(header) as Box<dyn Sliver>], body)
        .controller(outer.clone());
    let mut scene = BounceScene {
        runtime: Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap(),
        outer,
        inner,
        start: Instant::now(),
    };
    scene.frame(0);
    assert_eq!(origin.get(), 0.);
    let row = scene.bounds(&Key::Value(25_005)).unwrap();
    let y = row.origin.y + row.size.height / 2.;
    for (ms, delta, expected_origin) in [(10, -400., 56.), (600, 400., 0.)] {
        scene.touch(ms, PointerPhase::Down, y);
        scene.touch(ms + 16, PointerPhase::Move, y + delta);
        scene.touch(ms + 516, PointerPhase::Up, y + delta);
        scene.frame(ms + 516);
        assert_eq!(sample.get(), (56., true));
        assert_eq!(origin.get(), expected_origin);
        assert!(scene.bounds(&HEADER).is_some());
    }
}

#[test]
fn a_fixed_pinned_header_does_not_make_a_short_nested_body_draggable() {
    use incular_widgets::{
        CustomScrollView, SliverFixedExtentList, SliverOverlapAbsorber, SliverResizingHeader,
    };

    for (rows, scrolls) in [(10, false), (100, true)] {
        let outer = ScrollController::new();
        let inner = ScrollController::new().with_nested_scope_participation(true);
        let header = SliverOverlapAbsorber::new(SliverResizingHeader::new(
            81.,
            81.,
            Widget::box_(Size::new(800., 81.), Color::BLACK),
        ));
        let body = CustomScrollView::new([Box::new(SliverFixedExtentList::new(rows, 20., |_| {
            Widget::box_(Size::new(800., 20.), Color::WHITE)
        })) as Box<dyn Sliver>])
        .controller(inner.clone());
        let view = NestedScrollView::new([Box::new(header) as Box<dyn Sliver>], body)
            .controller(outer.clone());
        let mut scene = BounceScene {
            runtime: Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap(),
            outer,
            inner,
            start: Instant::now(),
        };
        scene.frame(0);
        scene.touch(10, PointerPhase::Down, 300.);
        scene.touch(26, PointerPhase::Move, 280.);
        scene.touch(526, PointerPhase::Up, 280.);
        scene.frame(526);
        scene.frame(1_526);
        assert_eq!(scene.outer.offset(), 0.);
        assert_eq!(scene.inner.offset() > 0., scrolls);
    }
}

#[test]
fn the_overlap_absorber_remains_valid_when_its_header_moves_outside_the_first_screen() {
    use incular_config::EdgeInsets;
    use incular_widgets::{
        Padding, SliverOverlapAbsorber, SliverOverlapHandle, SliverResizingHeader,
    };
    use std::{cell::Cell, rc::Rc};

    let count = Rc::new(Cell::new(1_u64));
    let outer = ScrollController::new();
    let handle = SliverOverlapHandle::new();
    let widget = Widget::stateful_builder(count.clone(), {
        let (count, outer, handle) = (count.clone(), outer.clone(), handle.clone());
        move |_| {
            let body = Padding::new(
                EdgeInsets::only(0., 50., 0., 0.),
                ListView::new((0..3).map(|_| {
                    Padding::new(
                        EdgeInsets::all(20.),
                        Widget::box_(Size::new(760., 200.), Color::WHITE),
                    )
                })),
            );
            let mut headers: Vec<Box<dyn Sliver>> = (0..count.get())
                .map(|_| {
                    Box::new(SliverToBoxAdapter::new(Padding::new(
                        EdgeInsets::all(20.),
                        Widget::box_(Size::new(760., 200.), Color::WHITE),
                    ))) as Box<dyn Sliver>
                })
                .collect();
            let absorber = SliverOverlapAbsorber::new(SliverResizingHeader::new(
                56.,
                56.,
                Widget::box_(Size::new(800., 56.), Color::BLACK).with_key(HEADER),
            ))
            .with_handle(handle.clone());
            headers.push(Box::new(absorber));
            NestedScrollView::new(headers, body)
                .controller(outer.clone())
                .into()
        }
    });
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, widget).into()).unwrap();
    let start = Instant::now();
    let constraints = Constraints::tight(SIZE);
    runtime.run_frame_at(constraints, start).unwrap();
    assert!(runtime.tree().element_with_key(&HEADER).is_some());
    assert_eq!(handle.extent(), 56.);
    assert_eq!(outer.max_offset(), 240.);

    count.set(10);
    runtime
        .run_frame_at(constraints, start + Duration::from_millis(16))
        .unwrap();
    assert_eq!(handle.extent(), 56.);
    assert_eq!(outer.max_offset(), 2400.);
    assert_eq!(outer.offset(), 0.);
}

#[test]
fn each_inactive_nested_page_recovers_its_own_vertical_position() {
    use incular_config::EdgeInsets;
    use incular_widgets::{
        CustomScrollView, EnsureVisible, PageController, PageStorage, PageStorageBucket,
        PageStorageKey, PageView, Scrollable, SliverFixedExtentList, SliverHeaderScrollBehavior,
        SliverOverlapAbsorber, SliverOverlapInjector, SliverPadding, SliverResizingHeader,
    };
    use std::{cell::RefCell, rc::Rc};

    let outer = ScrollController::new();
    let pager = PageController::new();
    let bucket = PageStorageBucket::default();
    let positions: Rc<[RefCell<Option<ScrollController>>; 3]> = Rc::new(Default::default());
    let header = SliverOverlapAbsorber::new(
        SliverResizingHeader::new(
            104.,
            104.,
            Widget::box_(Size::new(800., 104.), Color::BLACK),
        )
        .scroll_behavior(SliverHeaderScrollBehavior::FloatingPinned)
        .snap(true),
    );
    let overlap = header.handle();
    let row14 = |page| Key::Value(26_000 + page as u64 * 100 + 14);
    let view = PageView::builder(3, {
        let positions = positions.clone();
        move |page| {
            let controller = ScrollController::new().with_nested_scope_participation(true);
            positions[page].replace(Some(controller.clone()));
            let rows = SliverFixedExtentList::new(30, 56., move |index| {
                Widget::box_(Size::new(784., 56.), Color::WHITE)
                    .with_key(Key::Value(26_000 + page as u64 * 100 + index as u64))
            });
            let contents: Vec<Box<dyn Sliver>> = vec![
                Box::new(SliverOverlapInjector::with_handle(overlap.clone())),
                Box::new(SliverPadding::new(EdgeInsets::all(8.), rows)),
            ];
            CustomScrollView::new(contents)
                .controller(controller)
                .page_storage_key(PageStorageKey::new(["Featured", "Popular", "Latest"][page]))
        }
    })
    .controller(pager.clone());
    let nested = NestedScrollView::new([Box::new(header) as Box<dyn Sliver>], view)
        .controller(outer.clone());
    let widget = Directionality::new(TextDirection::Ltr, PageStorage::with_bucket(bucket, nested));
    let mut runtime = Runtime::new(widget.into()).unwrap();
    let start = Instant::now();
    let time = |ms| start + Duration::from_millis(ms);
    let constraints = Constraints::tight(SIZE);
    runtime.run_frame_at(constraints, time(0)).unwrap();
    let position = |page: usize| positions[page].borrow().as_ref().unwrap().clone();
    assert_eq!(position(0).offset(), 0.);

    let ensure_row = |runtime: &mut Runtime, page: usize, begin: u64| {
        let key = row14(page);
        for i in 0..30 {
            if let Some(element) = runtime.tree().element_with_key(&key) {
                Scrollable::ensure_visible(runtime.tree(), element, EnsureVisible::new());
                runtime
                    .run_frame_at(constraints, time(begin + i * 16))
                    .unwrap();
                return;
            }
            wheel(runtime, time(begin + i * 16), 400., 50.);
            runtime
                .run_frame_at(constraints, time(begin + i * 16))
                .unwrap();
        }
        panic!("item 14 did not come into view on page {page}");
    };

    ensure_row(&mut runtime, 0, 16);
    let first = position(0).offset();
    assert!(first > 0.);
    assert!(pager.jump_to_page(1));
    runtime.run_frame_at(constraints, time(600)).unwrap();
    assert_eq!(pager.page(), Some(1.));
    assert_eq!(position(1).offset(), 0.);
    ensure_row(&mut runtime, 1, 616);
    let second = position(1).offset();
    assert!(second > 0.);
    wheel(&mut runtime, time(1120), 400., -20.);
    runtime.run_frame_at(constraints, time(1120)).unwrap();
    assert!(position(1).offset() < second);

    assert!(pager.jump_to_page(0));
    runtime.run_frame_at(constraints, time(1200)).unwrap();
    assert_eq!(pager.page(), Some(0.));
    assert_eq!(position(0).offset(), first);
}

#[test]
fn the_initial_nested_header_is_safe_to_rebuild_before_its_first_layout() {
    use incular_widgets::{Focus, FocusNode};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    let outer = ScrollController::new();
    let focus = FocusNode::new();
    let revision = Rc::new(Cell::new(0_u64));
    let calls = Rc::new(RefCell::new(Vec::new()));
    let build = |pass: u64| {
        let (calls, outer, revision, focus) = (
            calls.clone(),
            outer.clone(),
            revision.clone(),
            focus.clone(),
        );
        Widget::stateful_builder(revision.clone(), move |_| {
            let calls = calls.clone();
            let outer_for_header = outer.clone();
            let build_revision = revision.get();
            let nested = NestedScrollView::new(
                [],
                ListView::builder(10, |_| Widget::box_(Size::new(800., 20.), Color::WHITE)),
            )
            .controller(outer.clone())
            .header_sliver_builder(move |_, body_scrolled| {
                calls.borrow_mut().push((
                    pass,
                    build_revision,
                    body_scrolled,
                    outer_for_header.has_clients(),
                ));
                vec![Box::new(SliverToBoxAdapter::new(Widget::box_(
                    Size::new(800., 200.),
                    Color::BLACK,
                ))) as Box<dyn Sliver>]
            });
            let changed = revision.clone();
            let scope = Focus::new(nested)
                .node(focus.clone())
                .on_focus_change(move |_| changed.set(changed.get() + 1));
            Directionality::new(TextDirection::Ltr, scope).into()
        })
    };
    let mut runtime = Runtime::new(build(0)).unwrap();
    assert!(
        !outer.has_clients(),
        "the initial frame has not laid out a viewport"
    );
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, build(1)).unwrap();
    focus.request_focus();
    let start = Instant::now();
    let constraints = Constraints::tight(SIZE);
    runtime.run_frame_at(constraints, start).unwrap();
    runtime
        .run_frame_at(constraints, start + Duration::from_millis(16))
        .unwrap();
    assert!(focus.has_focus());
    assert!(revision.get() > 0, "a real focus callback ran");
    let calls = calls.borrow();
    assert!(
        calls
            .iter()
            .any(|&(pass, _, _, attached)| pass == 1 && !attached)
    );
    assert!(calls.iter().any(|&(_, revision, _, _)| revision > 0));
    assert!(calls.iter().all(|&(_, _, scrolled, _)| !scrolled));
}

#[test]
#[should_panic(expected = "SliverOverlapInjector has found no absorbed extent to inject")]
fn an_explicit_overlap_injector_diagnoses_a_handle_without_an_absorber() {
    use incular_widgets::{CustomScrollView, SliverOverlapHandle, SliverOverlapInjector};

    let body = CustomScrollView::new([
        Box::new(SliverOverlapInjector::with_handle(
            SliverOverlapHandle::new(),
        )) as Box<dyn Sliver>,
        Box::new(SliverToBoxAdapter::new(Widget::box_(
            Size::new(800., 850.),
            Color::WHITE,
        ))),
    ]);
    let view = NestedScrollView::new([], body);
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
    let _ = runtime.run_frame_at(Constraints::tight(SIZE), Instant::now());
}

#[test]
fn nested_header_and_body_rects_move_continuously_through_leading_bounce() {
    use incular_config::TargetPlatform::{Ios, MacOs};
    use incular_widgets::{ScrollBehavior, ScrollConfiguration, SingleChildScrollView};
    const BODY: Key = Key::Value(27_000);

    for platform in [Ios, MacOs] {
        let outer = ScrollController::new();
        let inner = ScrollController::new().with_nested_scope_participation(true);
        let header: Box<dyn Sliver> = Box::new(SliverToBoxAdapter::new(
            Widget::box_(Size::new(800., 100.), Color::BLACK).with_key(HEADER),
        ));
        let body = SingleChildScrollView::new(
            Widget::box_(Size::new(800., 1000.), Color::WHITE).with_key(BODY),
        )
        .controller(inner.clone());
        let view = NestedScrollView::new([header], body).controller(outer.clone());
        let config = ScrollConfiguration::new(view)
            .behavior(ScrollBehavior::new().platform(platform).scrollbars(false));
        let mut scene = BounceScene {
            runtime: Runtime::new(Directionality::new(TextDirection::Ltr, config).into()).unwrap(),
            outer,
            inner,
            start: Instant::now(),
        };
        let expected =
            |y, height| Rect::from_origin_size(Offset::new(0., y), Size::new(800., height));
        scene.frame(0);
        assert_eq!(scene.bounds(&HEADER), Some(expected(0., 100.)));
        assert_eq!(scene.bounds(&BODY), Some(expected(100., 1000.)));
        scene.touch(10, PointerPhase::Down, 10.);
        scene.touch(26, PointerPhase::Move, 0.);
        scene.frame(26);
        assert_eq!(scene.bounds(&HEADER), Some(expected(-10., 100.)));
        assert_eq!(scene.bounds(&BODY), Some(expected(90., 1000.)));
        scene.touch(42, PointerPhase::Move, 10.);
        scene.frame(42);
        assert_eq!(scene.bounds(&HEADER), Some(expected(0., 100.)));
        assert_eq!(scene.bounds(&BODY), Some(expected(100., 1000.)));
        for (ms, y) in [(58, 20.), (66, 30.), (74, 40.)] {
            scene.touch(ms, PointerPhase::Move, y);
        }
        scene.frame(74);
        assert_eq!(scene.bounds(&HEADER), Some(expected(0., 100.)));
        assert!((100. ..130.).contains(&scene.bounds(&BODY).unwrap().origin.y));
        scene.touch(90, PointerPhase::Move, 39.);
        scene.frame(90);
        assert_eq!(scene.bounds(&HEADER), Some(expected(0., 100.)));
        assert!((100. ..129.).contains(&scene.bounds(&BODY).unwrap().origin.y));
        for (ms, y) in [(106, 29.), (122, 49.)] {
            scene.touch(ms, PointerPhase::Move, y);
            scene.frame(ms);
            assert_eq!(scene.bounds(&HEADER), Some(expected(0., 100.)));
        }
        scene.touch(622, PointerPhase::Up, 49.);
    }
}

#[test]
fn nested_header_height_survives_body_switches_and_expands_from_a_header_fling() {
    use incular_widgets::{PageController, PageView, SliverResizingHeader};

    let outer = ScrollController::new();
    let pages = PageController::new();
    let first = ScrollController::new().with_nested_scope_participation(true);
    let row = |height, index| {
        Widget::box_(Size::new(800., height), Color::WHITE)
            .with_key(Key::Value(27_100 + index as u64))
    };
    let body = PageView::new([
        Widget::from(
            ListView::new([row(300., 1), row(200., 2), row(100., 3), row(50., 4)])
                .controller(first.clone()),
        ),
        Widget::from(ListView::new([row(100., 5)])),
        Widget::from(incular_widgets::Center::new(row(20., 6))),
    ])
    .controller(pages.clone());
    let header: Box<dyn Sliver> = Box::new(SliverResizingHeader::new(
        104.,
        200.,
        Widget::box_(Size::new(800., 200.), Color::BLACK).with_key(HEADER),
    ));
    let view = NestedScrollView::new([header], body).controller(outer.clone());
    let mut scene = BounceScene {
        runtime: Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap(),
        outer,
        inner: first,
        start: Instant::now(),
    };
    let height = |scene: &BounceScene| scene.bounds(&HEADER).unwrap().size.height;
    let visible = |scene: &BounceScene, index| {
        scene
            .bounds(&Key::Value(27_100 + index as u64))
            .is_some_and(|rect| rect.intersects(Rect::from_origin_size(Offset::ZERO, SIZE)))
    };
    scene.frame(0);
    assert_eq!(height(&scene), 200.);
    assert!(visible(&scene, 2));
    assert!(!visible(&scene, 3) && !visible(&scene, 5));
    for (i, current) in [180., 160., 140.].into_iter().enumerate() {
        let at = 10 + i as u64 * 600;
        scene.touch(at, PointerPhase::Down, 90.);
        scene.touch(at + 16, PointerPhase::Move, 70.);
        scene.touch(at + 516, PointerPhase::Up, 70.);
        scene.frame(at + 516);
        assert_eq!(height(&scene), current);
    }
    assert!(!visible(&scene, 4));
    let end = scene.fling(
        scene.start + Duration::from_millis(1800),
        90.,
        -50.,
        10_000.,
    );
    for i in 0..=150 {
        scene.frame_at(end + Duration::from_millis(i * 16));
        if !scene.outer.is_scrolling() && !scene.inner.is_scrolling() {
            break;
        }
    }
    assert!(visible(&scene, 4));
    let collapsed_height = height(&scene);
    assert!(collapsed_height < 140.);

    assert!(pages.jump_to_page(1));
    scene.frame(4300);
    assert!(!visible(&scene, 4));
    assert!(visible(&scene, 5));
    assert!(pages.jump_to_page(2));
    scene.frame(4350);
    assert!(!visible(&scene, 5));
    assert!(visible(&scene, 6));
    assert_eq!(height(&scene), collapsed_height);

    let end = scene.fling(scene.start + Duration::from_millis(4400), 90., 50., 10_000.);
    for i in 0..=150 {
        scene.frame_at(end + Duration::from_millis(i * 16));
        if !scene.outer.is_scrolling() && !scene.inner.is_scrolling() {
            break;
        }
    }
    assert!(visible(&scene, 6));
    assert_eq!(height(&scene), 200.);
}

#[test]
fn a_nested_header_uses_the_custom_ballistic_sample_even_on_a_stationary_release() {
    use incular_scroll::{FlingSimulation, ScrollPhysics};

    let outer = ScrollController::new();
    let sample = std::rc::Rc::new(std::cell::Cell::new((0., false)));
    let header = RecordedHeader {
        header: Box::new(
            incular_widgets::SliverResizingHeader::new(
                56.,
                56.,
                Widget::box_(Size::new(800., 56.), Color::BLACK).with_key(HEADER),
            )
            .scroll_behavior(incular_widgets::SliverHeaderScrollBehavior::Floating),
        ),
        sample: sample.clone(),
        origin: None,
    };
    let physics = ScrollPhysics::clamping().with_ballistic_factory(|metrics, velocity| {
        assert_eq!(metrics.pixels, 0.);
        assert_eq!(metrics.max_scroll_extent, 56.);
        assert_eq!(metrics.viewport_dimension, 600.);
        assert_eq!(velocity, 0.);
        let base = ScrollPhysics::clamping();
        Some(FlingSimulation::scroll_spring(
            base.spring(),
            1000.,
            1000.,
            1000.,
            base.tolerance(),
        ))
    });
    let view = NestedScrollView::new(
        [Box::new(header) as Box<dyn Sliver>],
        Widget::box_(Size::ZERO, Color::WHITE),
    )
    .controller(outer.clone())
    .physics(physics);
    let mut scene = BounceScene {
        runtime: Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap(),
        outer,
        inner: ScrollController::new(),
        start: Instant::now(),
    };
    scene.frame(0);
    assert_eq!(sample.get(), (56., true));
    let before = scene.bounds(&HEADER).unwrap();
    scene.touch(500, PointerPhase::Down, 28.);
    scene.touch(508, PointerPhase::Move, 48.);
    scene.touch(516, PointerPhase::Move, 228.);
    scene.touch(1016, PointerPhase::Up, 228.);
    assert_eq!(
        scene.outer.offset(),
        0.,
        "drag alone clamps at the leading edge"
    );
    scene.frame(1036);
    assert!(scene.outer.offset() > 0.);
    assert!(sample.get().0 < 56.);
    if let Some(after) = scene.bounds(&HEADER) {
        assert!(
            after.origin.y + after.size.height / 2. < before.origin.y + before.size.height / 2.
        );
    }
}

#[cfg(debug_assertions)]
#[test]
fn overlap_handle_reports_one_creation_and_one_disposal_across_its_clones() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};
    use incular_widgets::SliverOverlapHandle;
    use std::{cell::RefCell, rc::Rc};

    let events = Rc::new(RefCell::new(Vec::new()));
    let _observer = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.class_name == "SliverOverlapAbsorberHandle" {
                events.borrow_mut().push(event);
            }
        }
    });
    let handle = SliverOverlapHandle::new();
    assert_eq!(events.borrow().len(), 1);
    assert_eq!(events.borrow()[0].kind, ObjectEventKind::Created);
    assert_eq!(events.borrow()[0].library, "widgets");
    let clone = handle.clone();
    drop(handle);
    assert_eq!(events.borrow().len(), 1);
    drop(clone);
    let events = events.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
    assert_eq!(events[0].id, events[1].id);
}

#[test]
fn nested_primary_inheritance_keeps_explicit_and_opted_out_bodies_independent() {
    use incular_scroll::ScrollNotificationType::Update;
    use incular_widgets::NotificationListener;
    use std::{cell::Cell, rc::Rc};

    for (explicit, primary, participates) in [
        (false, None, true),
        (false, Some(true), true),
        (false, Some(false), false),
        (true, None, false),
    ] {
        let outer = ScrollController::new();
        let independent = explicit.then(ScrollController::new);
        let mut body = ListView::new([Widget::box_(Size::new(800., 1400.), Color::WHITE)])
            .drag_start_behavior(incular_core::DragStartBehavior::Down);
        if let Some(primary) = primary {
            body = body.primary(primary);
        }
        if let Some(independent) = &independent {
            body = body.controller(independent.clone());
        }
        let seen = Rc::new(Cell::new(0.));
        let body = NotificationListener::new(body).on_notification({
            let seen = seen.clone();
            move |notification| {
                if notification.kind == Update {
                    seen.set(notification.metrics.pixels);
                }
                false
            }
        });
        let mut runtime = Runtime::new(tree(&outer, body.into(), 100., None)).unwrap();
        let start = Instant::now();
        let time = |ms| start + Duration::from_millis(ms);
        let constraints = Constraints::tight(SIZE);
        runtime.run_frame_at(constraints, time(0)).unwrap();
        let scope = outer.nested_outer_coordinator().unwrap();
        assert_eq!(
            scope.inner().is_some(),
            participates,
            "{explicit:?} {primary:?}"
        );
        pointer(&mut runtime, time(10), PointerPhase::Down, 300.);
        pointer(&mut runtime, time(26), PointerPhase::Move, 150.);
        runtime.run_frame_at(constraints, time(26)).unwrap();
        let expected_outer = if participates { 100. } else { 0. };
        assert_eq!(outer.offset(), expected_outer, "{explicit:?} {primary:?}");
        let body_position = independent.or_else(|| scope.inner());
        if let Some(position) = &body_position {
            assert_eq!(position.offset(), 150. - expected_outer);
        }
        assert_eq!(
            seen.get(),
            150. - expected_outer,
            "drag {explicit:?} {primary:?}"
        );
        assert_eq!(scope.inner().is_some(), participates);
        pointer(&mut runtime, time(526), PointerPhase::Up, 150.);

        wheel(&mut runtime, time(550), 300., 30.);
        runtime.run_frame_at(constraints, time(550)).unwrap();
        assert_eq!(outer.offset(), expected_outer);
        if let Some(position) = &body_position {
            assert_eq!(position.offset(), 180. - expected_outer);
        }
        assert_eq!(
            seen.get(),
            180. - expected_outer,
            "wheel {explicit:?} {primary:?}"
        );
        assert_eq!(scope.inner().is_some(), participates);
    }
}

#[test]
fn idle_resize_updates_paint_and_hit_before_the_unchanged_body_rebuilds() {
    use incular_widgets::{
        CustomScrollView, GestureDetector, PinnedHeaderSliver, SliverFixedExtentList,
        SliverOverlapAbsorber, SliverOverlapHandle, SliverOverlapInjector, SliverResizingHeader,
    };
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    const BODY_VIEW: Key = Key::Value(29_000);
    const INNER_HIT: Key = Key::Value(29_001);
    const OUTER_HIT: Key = Key::Value(29_002);
    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let extent = Rc::new(Cell::new(56_u64));
    let origin = Rc::new(Cell::new(f32::NAN));
    let sample = Rc::new(Cell::new((0., false)));
    let hits = Rc::new(RefCell::new(Vec::new()));
    let handle = SliverOverlapHandle::new();
    let inner_header = RecordedHeader {
        header: Box::new(PinnedHeaderSliver::new(
            Widget::from(
                GestureDetector::new(Widget::box_(Size::new(800., 56.), Color::WHITE)).on_tap({
                    let hits = hits.clone();
                    move || hits.borrow_mut().push("inner")
                }),
            )
            .with_key(INNER_HIT),
        )),
        sample: sample.clone(),
        origin: Some(origin.clone()),
    };
    let body = Widget::from(
        CustomScrollView::new([
            Box::new(SliverOverlapInjector::with_handle(handle.clone())) as Box<dyn Sliver>,
            Box::new(inner_header),
            Box::new(SliverFixedExtentList::new(30, 50., |_| {
                Widget::box_(Size::new(800., 50.), Color::WHITE)
            })),
        ])
        .controller(inner.clone()),
    )
    .with_key(BODY_VIEW);
    let view = Widget::stateful_builder(extent.clone(), {
        let (outer, extent, hits) = (outer.clone(), extent.clone(), hits.clone());
        move |_| {
            let height = extent.get() as f32;
            let header = SliverOverlapAbsorber::new(SliverResizingHeader::new(
                height,
                height,
                Widget::from(
                    GestureDetector::new(Widget::box_(Size::new(800., height), Color::BLACK))
                        .on_tap({
                            let hits = hits.clone();
                            move || hits.borrow_mut().push("outer")
                        }),
                )
                .with_key(OUTER_HIT),
            ))
            .with_handle(handle.clone());
            NestedScrollView::new([Box::new(header) as Box<dyn Sliver>], body.clone())
                .controller(outer.clone())
                .into()
        }
    });
    let mut scene = BounceScene {
        runtime: Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap(),
        outer,
        inner,
        start: Instant::now(),
    };
    scene.frame(0);
    scene.touch(10, PointerPhase::Down, 300.);
    scene.touch(26, PointerPhase::Move, -100.);
    scene.touch(526, PointerPhase::Up, -100.);
    scene.frame(526);
    assert_eq!(scene.inner.offset(), 400.);
    let viewport = scene.runtime.tree().element_with_key(&BODY_VIEW).unwrap();
    let attachment = scene.inner.attachment_id();

    for (at, height, target) in [(600, 56, "inner"), (700, 80, "outer"), (800, 56, "inner")] {
        extent.set(height);
        scene.frame(at);
        assert_eq!(
            scene.runtime.tree().element_with_key(&BODY_VIEW),
            Some(viewport)
        );
        assert_eq!(scene.inner.attachment_id(), attachment);
        assert_eq!(scene.inner.offset(), 400.);
        assert_eq!(sample.get(), (56., true));
        assert_eq!(origin.get(), height as f32, "{target} at {height}");
        assert_eq!(scene.bounds(&INNER_HIT).unwrap().origin.y, height as f32);
        assert_eq!(scene.bounds(&OUTER_HIT).unwrap().size.height, height as f32);
        assert!(!scene.inner.is_scrolling());
        scene.touch(at + 8, PointerPhase::Down, 70.);
        scene.touch(at + 16, PointerPhase::Up, 70.);
        assert_eq!(hits.borrow().last().copied(), Some(target));
    }
    assert_eq!(*hits.borrow(), ["inner", "outer", "inner"]);
}
