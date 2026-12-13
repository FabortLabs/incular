use std::time::Duration;

#[path = "../../incular-widgets/tests/common/visible.rs"]
mod visible;

use incular_animation::{AnimationStyle, Curve};
use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{
    Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Rect, Size,
    time::Instant,
};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_widgets::{
    ColoredBox, CustomScrollView, Directionality, FloatingHeaderSnapMode, RawPointerEvent,
    SizedBox, Sliver, SliverFloatingHeader, SliverList, Text, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const HEADER: &str = "header";
const HEADER_COLOR: Color = Color::rgba(30, 170, 209, 255);

fn box_on(axis: Axis, extent: f32) -> SizedBox {
    match axis {
        Axis::Vertical => SizedBox::new().height(extent),
        Axis::Horizontal => SizedBox::new().width(extent),
    }
}

fn header(axis: Axis) -> SliverFloatingHeader {
    SliverFloatingHeader::new(box_on(axis, 200.).child(ColoredBox::new(
        HEADER_COLOR,
        Widget::from(Text::new(HEADER)).with_key(HEADER),
    )))
}

struct View {
    runtime: Runtime,
    position: ScrollController,
    axis: Axis,
    reverse: bool,
    now: Instant,
    pointer: u64,
    header_paints: bool,
}

impl View {
    fn new(axis: Axis, reverse: bool, header: SliverFloatingHeader) -> Self {
        let rows = SliverList::builder(100, move |index| {
            Widget::from(box_on(axis, 100.).child(Text::new(format!("item {index}"))))
                .with_key(index as u64)
        });
        let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(header), Box::new(rows)];
        let position = ScrollController::new();
        let root = Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new(slivers)
                .scroll_direction(axis)
                .reverse(reverse)
                .controller(position.clone()),
        );
        let mut view = Self {
            runtime: Runtime::new(root.into()).unwrap(),
            position,
            axis,
            reverse,
            now: Instant::now(),
            pointer: 0,
            header_paints: false,
        };
        view.settle();
        view
    }

    fn pump(&mut self, delay: Duration) {
        self.now += delay;
        let (list, _) = self
            .runtime
            .run_frame_at(Constraints::tight(VIEW), self.now)
            .unwrap();
        self.header_paints = contains_header(&list);
        self.runtime.tree().verify_invariants().unwrap();
    }

    fn settle(&mut self) {
        for _ in 0..240 {
            self.pump(Duration::from_millis(17));
            if !self.runtime.frame_requested() {
                return;
            }
        }
        panic!("header did not settle");
    }

    fn sample(&mut self, phase: PointerPhase, travel: f32) {
        let start = Offset::new(400., 300.);
        let sign = if self.reverse { -1. } else { 1. };
        let delta = travel * sign;
        let at = match self.axis {
            Axis::Vertical => start + Offset::new(0., delta),
            Axis::Horizontal => start + Offset::new(delta, 0.),
        };
        let _ = self.runtime.handle_raw_pointer_event(RawPointerEvent::new(
            self.pointer,
            2,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            at,
            phase,
            self.now,
        ));
    }

    fn drag(&mut self, travel: f32) {
        self.pointer += 1;
        let base = self.now + Duration::from_millis(1);
        self.now = base;
        self.sample(PointerPhase::Down, 0.);
        for step in 1..=30 {
            self.now = base + Duration::from_micros(500_000 * step / 30);
            self.sample(PointerPhase::Move, travel * step as f32 / 30.);
            self.pump(Duration::ZERO);
        }
        self.sample(PointerPhase::Up, travel);
        self.pump(Duration::ZERO);
    }

    fn rect(&self, key: impl Into<incular_widgets::internal::Key>) -> Rect {
        let tree = self.runtime.tree();
        let id = tree.element_with_key(&key.into()).unwrap();
        tree.element_bounds(id).unwrap()
    }

    fn initial_header(&self) -> Rect {
        let (origin, size) = match (self.axis, self.reverse) {
            (Axis::Vertical, false) => (Offset::ZERO, Size::new(800., 200.)),
            (Axis::Horizontal, false) => (Offset::ZERO, Size::new(200., 600.)),
            (Axis::Vertical, true) => (Offset::new(0., 400.), Size::new(800., 200.)),
            (Axis::Horizontal, true) => (Offset::new(600., 0.), Size::new(200., 600.)),
        };
        Rect::from_origin_size(origin, size)
    }
}

fn contains_header(list: &DisplayList) -> bool {
    visible::visible(list)
        .commands()
        .iter()
        .any(|command| match command {
            PaintCommand::Rect { color, .. }
            | PaintCommand::RRect {
                brush: Brush::Solid(color),
                ..
            } => *color == HEADER_COLOR,
            _ => false,
        })
}

/// sliver_floating_header_test.dart:9
#[test]
fn real_drags_hide_and_reveal_the_header_in_all_axis_directions() {
    for axis in [Axis::Vertical, Axis::Horizontal] {
        for reverse in [false, true] {
            let mut view = View::new(axis, reverse, header(axis));
            let initial = view.initial_header();
            assert_eq!(view.rect(HEADER), initial);
            assert!(view.header_paints);
            assert_eq!(axis.main_extent(view.rect(0u64).size), 100.);
            let last = if axis == Axis::Vertical { 3 } else { 5 };
            assert_eq!(axis.main_extent(view.rect(last as u64).size), 100.);
            for (travel, visible) in [(-200., false), (25., true), (25., true), (-25., false)] {
                view.drag(travel);
                view.settle();
                assert_eq!(
                    view.header_paints, visible,
                    "{axis:?} reverse={reverse}, drag {travel}"
                );
                if visible {
                    assert_eq!(view.rect(HEADER), initial);
                }
            }
        }
    }
}

/// sliver_floating_header_test.dart:174
#[test]
fn a_linear_one_second_snap_samples_the_release_midpoint_and_endpoint() {
    let header = header(Axis::Vertical).animation_style(
        AnimationStyle::new()
            .duration(Duration::from_secs(1))
            .reverse_duration(Duration::from_secs(1))
            .curve(Curve::Linear)
            .reverse_curve(Curve::Linear),
    );
    let mut view = View::new(Axis::Vertical, false, header);
    assert_eq!(view.rect(HEADER), view.initial_header());
    view.drag(-200.);
    view.settle();
    assert!(!view.header_paints);
    view.drag(25.);
    for (delay, y) in [(0, -175.), (500, -87.5), (500, 0.)] {
        view.pump(Duration::from_millis(delay));
        assert_eq!(
            view.rect(HEADER),
            Rect::from_origin_size(Offset::new(0., y), Size::new(800., 200.))
        );
    }
}

/// sliver_floating_header_test.dart:237
#[test]
fn overlay_and_scroll_snaps_differ_by_exactly_the_header_extent() {
    for (mode, taken) in [
        (FloatingHeaderSnapMode::Overlay, 0.),
        (FloatingHeaderSnapMode::Scroll, 200.),
    ] {
        let mut view = View::new(
            Axis::Vertical,
            false,
            header(Axis::Vertical).snap_mode(mode),
        );
        assert_eq!(view.rect(HEADER), view.initial_header());
        assert_eq!(view.rect(0u64).origin.y, 200.);
        view.drag(-200.);
        view.settle();
        assert!(!view.header_paints);
        let before = view.rect(0u64).origin.y;
        assert!(before < 0.);
        view.drag(25.);
        view.settle();
        assert_eq!(view.rect(0u64).origin.y, before + 25. + taken);
        if mode == FloatingHeaderSnapMode::Overlay {
            view.drag(200.);
            view.settle();
            assert_eq!(view.rect(HEADER), view.initial_header());
            assert_eq!(view.rect(0u64).origin.y, 200.);
        }
    }
}

#[test]
fn conceal_uses_its_own_duration_and_curve_after_a_linear_reveal() {
    let header = header(Axis::Vertical).animation_style(
        AnimationStyle::new()
            .duration(Duration::from_secs(1))
            .reverse_duration(Duration::from_millis(200))
            .curve(Curve::Linear)
            .reverse_curve(Curve::EaseIn),
    );
    let mut view = View::new(Axis::Vertical, false, header);
    assert!(view.position.jump_to(400.));
    view.settle();
    assert!(!view.header_paints);
    view.drag(25.);
    assert_eq!(view.rect(HEADER).origin.y, -175.);
    view.pump(Duration::from_millis(500));
    assert_eq!(view.rect(HEADER).origin.y, -87.5);
    view.pump(Duration::from_millis(500));
    assert_eq!(view.rect(HEADER).origin.y, 0.);

    view.drag(-25.);
    assert_eq!(view.rect(HEADER).origin.y, -25.);
    view.pump(Duration::from_millis(100));
    let expected = -25. - 175. * Curve::EaseIn.apply(0.5);
    let actual = view.rect(HEADER).origin.y;
    assert!((actual - expected).abs() < 0.001, "{actual} vs {expected}");
    view.pump(Duration::from_millis(100));
    assert!(!view.header_paints);
}
