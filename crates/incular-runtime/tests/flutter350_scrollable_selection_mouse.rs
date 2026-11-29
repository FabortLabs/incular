//! Native selection across mounted lazy-list members on either scroll axis.

use std::time::Duration;

use incular_config::{Axis, Constraints, TargetPlatform, TextDirection};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size,
    time::Instant,
};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_text::{TextSelection, TextStyle};
use incular_widgets::{
    Directionality, ListView, SelectableRegion, SelectionAreaController, Text, Widget,
    internal::ElementId,
};

const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};

struct ListSelection {
    runtime: Runtime,
    scroll: ScrollController,
    selection: SelectionAreaController,
    now: Instant,
}

impl ListSelection {
    fn mount(axis: Axis) -> Self {
        let scroll = ScrollController::new();
        let selection = SelectionAreaController::new();
        let list = ListView::builder(100, |index| {
            Widget::from(Text::new(format!("Item {index}")).style(TextStyle::new().font_size(20.)))
                .with_key(index as u64)
        })
        .item_extent(if axis == Axis::Horizontal { 90. } else { 28. })
        .scroll_direction(axis)
        .controller(scroll.clone());
        let region = SelectableRegion::new(list).controller(selection.clone());
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, region).into()).unwrap();
        runtime.set_text_target_platform(TargetPlatform::Linux);
        let mut environment = runtime.environment();
        environment.viewport = SIZE;
        runtime.set_environment(environment);
        let now = Instant::now();
        runtime.run_frame_at(Constraints::tight(SIZE), now).unwrap();
        Self {
            runtime,
            scroll,
            selection,
            now,
        }
    }

    fn frame(&mut self) {
        self.now += Duration::from_millis(8);
        self.runtime
            .run_frame_at(Constraints::tight(SIZE), self.now)
            .unwrap();
    }

    fn item(&self, index: u64) -> ElementId {
        self.runtime.tree().element_with_key(&index.into()).unwrap()
    }

    fn caret(&self, index: u64, offset: usize, vertical_jitter: f32) -> Offset {
        let tree = self.runtime.tree();
        let item = self.item(index);
        let (transform, _) = tree.element_geometry(item).unwrap();
        let layout = tree.text_layout(tree.render_id(item).unwrap()).unwrap();
        let line = &layout.lines[0];
        let x = layout
            .line_caret_positions(0)
            .iter()
            .find(|point| point.offset == offset)
            .unwrap()
            .x;
        transform.transform_point(Offset::new(x, line.top + 1. + vertical_jitter))
    }

    fn pointer_at(&mut self, phase: PointerPhase, position: Offset) {
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Mouse,
                buttons: if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                phase,
                position,
                sample: Default::default(),
            },
            self.now,
        );
    }

    fn press(&mut self, count: usize) {
        let at = self.caret(0, 2, 0.);
        for click in 1..=count {
            self.pointer_at(PointerPhase::Down, at);
            self.frame();
            if click < count {
                self.pointer_at(PointerPhase::Up, at);
                self.frame();
            }
        }
    }

    fn drag(&mut self, index: u64, offset: usize, jitter: f32) {
        self.pointer_at(PointerPhase::Move, self.caret(index, offset, jitter));
    }

    fn finish(&mut self, index: u64, offset: usize, jitter: f32) {
        self.pointer_at(PointerPhase::Up, self.caret(index, offset, jitter));
        self.frame();
        assert_eq!(
            self.scroll.offset(),
            0.,
            "mouse selection must not drag the list"
        );
    }

    fn expect(&self, index: u64, range: Option<(usize, usize)>) {
        let selections = self
            .runtime
            .tree()
            .retained_paragraph_selections(self.item(index));
        assert_eq!(
            selections,
            range
                .map(|(base, extent)| TextSelection::new(base, extent))
                .into_iter()
                .collect::<Vec<_>>(),
            "Item {index}",
        );
    }
}

#[test]
fn one_click_drag_selects_characters_across_vertical_lazy_list_rows() {
    let mut scene = ListSelection::mount(Axis::Vertical);
    scene.press(1);
    scene.drag(0, 4, 0.);
    scene.frame();
    scene.expect(0, Some((2, 4)));
    scene.drag(1, 5, 0.);
    scene.expect(0, Some((2, 6)));
    scene.expect(1, Some((0, 5)));
    scene.drag(3, 3, 0.);
    for (index, range) in [(0, (2, 6)), (1, (0, 6)), (2, (0, 6)), (3, (0, 3))] {
        scene.expect(index, Some(range));
    }
    scene.finish(3, 3, 0.);
    assert!(scene.selection.selected_text().starts_with("em 0"));
}

#[test]
fn one_click_drag_selects_characters_across_horizontal_lazy_list_items() {
    let mut scene = ListSelection::mount(Axis::Horizontal);
    scene.press(1);
    scene.drag(0, 4, 0.);
    scene.frame();
    scene.expect(0, Some((2, 4)));
    scene.drag(1, 5, 5.);
    scene.expect(0, Some((2, 6)));
    scene.expect(1, Some((0, 5)));
    scene.finish(1, 5, 5.);
}

#[test]
fn two_click_drag_selects_words_and_spaces_across_vertical_lazy_list_rows() {
    let mut scene = ListSelection::mount(Axis::Vertical);
    scene.press(2);
    scene.expect(0, Some((0, 4)));
    scene.drag(0, 4, 0.);
    scene.frame();
    scene.expect(0, Some((0, 5)));
    scene.drag(1, 4, 0.);
    scene.expect(0, Some((0, 6)));
    scene.expect(1, Some((0, 5)));
    scene.drag(3, 3, 0.);
    scene.expect(0, Some((0, 6)));
    scene.expect(1, Some((0, 6)));
    scene.expect(3, Some((0, 4)));
    scene.finish(3, 3, 0.);
}

#[test]
fn two_click_drag_selects_words_and_spaces_across_horizontal_lazy_list_items() {
    let mut scene = ListSelection::mount(Axis::Horizontal);
    scene.press(2);
    scene.expect(0, Some((0, 4)));
    scene.drag(0, 4, 0.);
    scene.frame();
    scene.expect(0, Some((0, 5)));
    scene.drag(1, 5, 5.);
    scene.expect(0, Some((0, 6)));
    scene.expect(1, Some((0, 6)));
    scene.finish(1, 5, 5.);
}

#[test]
fn three_click_drag_selects_all_rows_crossed_in_a_vertical_lazy_list() {
    let mut scene = ListSelection::mount(Axis::Vertical);
    scene.press(3);
    scene.expect(0, Some((0, 6)));
    for (index, offset) in [(1, 4), (3, 3), (4, 3)] {
        scene.expect(index, None);
        scene.drag(index, offset, 0.);
        for selected in 0..=index {
            scene.expect(selected, Some((0, 6)));
        }
    }
    scene.finish(4, 3, 0.);
}

#[test]
fn three_click_drag_selects_horizontal_items_even_below_their_text_line() {
    let mut scene = ListSelection::mount(Axis::Horizontal);
    scene.press(3);
    scene.expect(0, Some((0, 6)));
    for index in [1, 2] {
        scene.expect(index, None);
        scene.drag(index, 5, 50.);
        for selected in 0..=index {
            scene.expect(selected, Some((0, 6)));
        }
    }
    scene.finish(2, 5, 50.);
}
