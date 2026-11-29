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
        let inner = ScrollController::new();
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
        let inner = ScrollController::new();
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
    let inner = ScrollController::new();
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
