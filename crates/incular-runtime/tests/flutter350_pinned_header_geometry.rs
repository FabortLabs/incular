use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_widgets::{
    CustomScrollView, Directionality, PinnedHeaderSliver, Sliver, SliverList, Text, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

struct View {
    runtime: Runtime,
    position: ScrollController,
}

impl View {
    fn new(axis: Axis, reverse: bool, slivers: Vec<Box<dyn Sliver>>) -> Self {
        let position = ScrollController::new();
        let widget = Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new(slivers)
                .scroll_direction(axis)
                .reverse(reverse)
                .controller(position.clone()),
        );
        let mut view = Self {
            runtime: Runtime::new(widget.into()).unwrap(),
            position,
        };
        view.pump();
        view
    }

    fn pump(&mut self) {
        self.runtime.run_frame(Constraints::tight(VIEW)).unwrap();
        self.runtime.tree().verify_invariants().unwrap();
    }

    fn jump(&mut self, offset: f32) {
        // Flutter ScrollPosition.moveTo clamps the default target.
        let target = offset.clamp(self.position.min_offset(), self.position.max_offset());
        self.position.jump_to(target);
        self.pump();
        assert_eq!(self.position.offset(), target);
    }

    fn rect(&self, name: &str) -> Rect {
        let tree = self.runtime.tree();
        let id = tree
            .element_with_key(&name.into())
            .unwrap_or_else(|| panic!("missing {name}"));
        tree.element_bounds(id).unwrap()
    }

    fn corner(&self, name: &str, right: bool, bottom: bool) -> Offset {
        let tree = self.runtime.tree();
        let id = tree.element_with_key(&name.into()).unwrap();
        let size = tree.element_layout_size(id).unwrap();
        tree.element_local_to_global(
            id,
            Offset::new(
                if right { size.width } else { 0. },
                if bottom { size.height } else { 0. },
            ),
            None,
        )
        .unwrap()
    }
}

fn text(name: String) -> Widget {
    Widget::from(Text::new(name.clone())).with_key(name.as_str())
}

fn items(prefix: &'static str, count: usize) -> Box<dyn Sliver> {
    Box::new(SliverList::builder(count, move |index| {
        text(format!("{prefix}{index}"))
    }))
}

fn header(label: &str) -> Box<dyn Sliver> {
    Box::new(PinnedHeaderSliver::new(text(label.to_owned())))
}

fn end_y(rect: Rect) -> f32 {
    rect.origin.y + rect.size.height
}

fn assert_pin(view: &View, rect: Rect, axis: Axis, reverse: bool) {
    match (axis, reverse) {
        (Axis::Vertical, false) => {
            assert_eq!(rect.origin, Offset::ZERO);
            assert_eq!(rect.size.width, VIEW.width);
        }
        (Axis::Vertical, true) => {
            assert_eq!(rect.origin.x, 0.);
            assert_eq!(
                view.corner("PinnedHeaderSliver", false, true),
                Offset::new(0., VIEW.height),
                "{rect:?}"
            );
            assert_eq!(rect.size.width, VIEW.width);
        }
        (Axis::Horizontal, false) => {
            assert_eq!(rect.origin, Offset::ZERO);
            assert_eq!(rect.size.height, VIEW.height);
        }
        (Axis::Horizontal, true) => {
            assert_eq!(
                view.corner("PinnedHeaderSliver", true, false),
                Offset::new(VIEW.width, 0.),
                "{rect:?}"
            );
            assert_eq!(rect.origin.y, 0.);
            assert_eq!(rect.size.height, VIEW.height);
        }
    }
}

/// pinned_header_sliver_test.dart:12
#[test]
fn one_header_pins_for_both_axes_and_scroll_directions() {
    for axis in [Axis::Vertical, Axis::Horizontal] {
        for reverse in [false, true] {
            let mut view = View::new(
                axis,
                reverse,
                vec![header("PinnedHeaderSliver"), items("Item ", 100)],
            );
            let pinned = view.rect("PinnedHeaderSliver");
            assert_pin(&view, pinned, axis, reverse);
            let first = view.rect("Item 0");
            let row_extent = if axis == Axis::Vertical {
                first.size.height
            } else {
                first.size.width
            };
            assert!(row_extent > 0.);
            let visible = if axis == Axis::Vertical {
                (VIEW.height / row_extent) as usize - 1
            } else {
                ((VIEW.width - pinned.size.width) / row_extent) as usize
            };
            assert!(visible > 0);
            let _last = view.rect(&format!("Item {}", visible - 1));
            for offset in [5. * row_extent, -5. * row_extent] {
                view.jump(offset);
                let current = view.rect("PinnedHeaderSliver");
                assert_pin(&view, current, axis, reverse);
                assert_eq!(current.size, pinned.size);
            }
        }
    }
}

/// pinned_header_sliver_test.dart:147
#[test]
fn consecutive_pinned_headers_initially_stack_one_after_another() {
    let view = View::new(
        Axis::Vertical,
        false,
        vec![
            header("PinnedHeaderSliver 0"),
            header("PinnedHeaderSliver 1"),
            header("PinnedHeaderSliver 2"),
            items("Item ", 100),
        ],
    );
    let mut top = 0.;
    for index in 0..3 {
        let current = view.rect(&format!("PinnedHeaderSliver {index}"));
        assert_eq!(current.origin, Offset::new(0., top));
        assert_eq!(current.size.width, 800.);
        top = end_y(current);
    }
}

/// pinned_header_sliver_test.dart:179
#[test]
fn headers_with_intervening_rows_pin_only_after_reaching_the_prior_header() {
    let mut view = View::new(
        Axis::Vertical,
        false,
        vec![
            items("Item 0.", 2),
            header("PinnedHeaderSliver 0"),
            items("Item 1.", 2),
            header("PinnedHeaderSliver 1"),
            items("Item 2.", 2),
            header("PinnedHeaderSliver 2"),
            items("Item ", 100),
        ],
    );
    let item_height = view.rect("Item 0.0").size.height;
    assert!(item_height > 0.);
    let mut pinned = Vec::new();
    let mut top = 0.;
    for index in 0..3 {
        view.jump(item_height * 2. * ((index + 1) as f32));
        let current = view.rect(&format!("PinnedHeaderSliver {index}"));
        assert_eq!(current.origin, Offset::new(0., top));
        assert_eq!(current.size.width, 800.);
        top = end_y(current);
        pinned.push(current);
    }
    view.jump(item_height * 10.);
    for (index, expected) in pinned.into_iter().enumerate() {
        assert_eq!(view.rect(&format!("PinnedHeaderSliver {index}")), expected);
    }
}

#[test]
fn reversed_fractional_edge_agrees_for_geometry_pointer_and_semantic_actions() {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use incular_core::{PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, time::Instant};
    use incular_semantics::SemanticAction;
    use incular_widgets::{GestureDetector, HitTestBehavior, RawPointerEvent, Semantics, SizedBox};

    let pointer_count = Rc::new(Cell::new(0));
    let semantic_count = Rc::new(Cell::new(0));
    let hit = GestureDetector::new(SizedBox::expand())
        .behavior(HitTestBehavior::Opaque)
        .exclude_from_semantics(true)
        .on_tap({
            let pointer_count = pointer_count.clone();
            move || pointer_count.set(pointer_count.get() + 1)
        });
    let named = Semantics::new(hit)
        .container(true)
        .label("edge header")
        .on_tap({
            let semantic_count = semantic_count.clone();
            move || semantic_count.set(semantic_count.get() + 1)
        });
    let header = PinnedHeaderSliver::new(
        Widget::from(SizedBox::new().width(130.00401).child(named)).with_key("fractional"),
    );
    let mut view = View::new(
        Axis::Horizontal,
        true,
        vec![Box::new(header), items("Item ", 100)],
    );
    for offset in [0., 150.25, 500.5] {
        view.jump(offset);
        assert_eq!(
            view.corner("fractional", true, false),
            Offset::new(800., 0.)
        );
        let inside = Offset::new(800.0_f32.next_down(), 12.);
        let outside = Offset::new(800., 12.);
        let semantic_before = semantic_count.get();
        assert!(
            view.runtime
                .dispatch_semantic_action_at(inside, SemanticAction::Activate)
        );
        assert_eq!(semantic_count.get(), semantic_before + 1);
        assert!(
            !view
                .runtime
                .dispatch_semantic_action_at(outside, SemanticAction::Activate)
        );

        let pointer_before = pointer_count.get();
        let now = Instant::now();
        for (pointer, point) in [(1, inside), (2, outside)] {
            for (phase, buttons, delay) in [
                (PointerPhase::Down, PRIMARY_POINTER_BUTTON, 0),
                (PointerPhase::Up, 0, 17),
            ] {
                let _ = view.runtime.handle_raw_pointer_event(RawPointerEvent::new(
                    pointer,
                    1,
                    PointerDeviceKind::Touch,
                    buttons,
                    point,
                    phase,
                    now + Duration::from_millis(delay),
                ));
            }
        }
        assert_eq!(pointer_count.get(), pointer_before + 1);
    }
}
