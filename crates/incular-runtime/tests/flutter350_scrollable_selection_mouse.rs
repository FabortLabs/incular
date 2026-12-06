//! Native selection across mounted lazy-list members on either scroll axis.

use std::time::Duration;

use incular_config::{Alignment, Axis, Constraints, EdgeInsets, TargetPlatform, TextDirection};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Offset,
    PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_scroll::{ScrollController, ScrollPhysics};
use incular_text::{TextSelection, TextStyle};
use incular_widgets::{
    Align, Center, Column, Directionality, FocusNode, ListView, PageController, PageView,
    Positioned, SelectableRegion, SelectionAreaController, SelectionHandleType,
    SingleChildScrollView, SizedBox, Text, Widget, internal::ElementId,
};

type SelectionCase = (u64, usize, usize, &'static [(u64, usize, usize, f32)]);

const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};

fn list(
    axis: Axis,
    count: usize,
    extent: f32,
    scroll: ScrollController,
    centered: bool,
) -> ListView {
    ListView::builder(count, move |index| {
        let text =
            Widget::from(Text::new(format!("Item {index}")).style(TextStyle::new().font_size(20.)))
                .with_key(index as u64);
        if centered {
            Widget::from(Center::new(text))
        } else {
            text
        }
    })
    .item_extent(extent)
    .scroll_direction(axis)
    .controller(scroll)
}

struct ListSelection {
    runtime: Runtime,
    scroll: ScrollController,
    selection: SelectionAreaController,
    now: Instant,
}

impl ListSelection {
    fn mount(axis: Axis) -> Self {
        Self::mount_with(axis, 100, if axis == Axis::Horizontal { 90. } else { 28. })
    }

    fn mount_with(axis: Axis, count: usize, extent: f32) -> Self {
        let scroll = ScrollController::new();
        let list = list(axis, count, extent, scroll.clone(), false);
        Self::mount_scene(list, scroll)
    }

    fn mount_scene(child: impl Into<Widget>, scroll: ScrollController) -> Self {
        let selection = SelectionAreaController::new();
        let region = SelectableRegion::new(child).controller(selection.clone());
        Self::mount_region(region, scroll, selection)
    }

    fn mount_region(
        region: SelectableRegion,
        scroll: ScrollController,
        selection: SelectionAreaController,
    ) -> Self {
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
        self.advance(8);
    }

    fn advance(&mut self, millis: u64) {
        self.now += Duration::from_millis(millis);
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
                buttons: if matches!(phase, PointerPhase::Up | PointerPhase::Cancel) {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                    .then_some(PRIMARY_POINTER_BUTTON),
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

fn verify_drag_past_list_edge(axis: Axis, forward: bool) {
    // Match the pinned fixture's logical list length without depending on
    // Flutter's Ahem glyph metrics for sizing the native scroll extent.
    let (count, extent, max) = if axis == Axis::Vertical {
        (100, 48., 4200.)
    } else {
        (10, 288., 2080.)
    };
    let mut scene = ListSelection::mount_with(axis, count, extent);
    let starting = if forward {
        scene.press(1);
        0.
    } else {
        let offset = if axis == Axis::Vertical { 4000. } else { max };
        assert!(scene.scroll.jump_to(offset));
        scene.frame();
        scene.pointer_at(PointerPhase::Down, Offset::new(400., 300.));
        scene.frame();
        offset
    };
    assert_eq!(scene.scroll.offset(), starting);
    let inside = match (axis, forward) {
        (Axis::Vertical, true) => Offset::new(400., 599.),
        (Axis::Vertical, false) => Offset::new(400., 1.),
        (Axis::Horizontal, true) => Offset::new(799., 300.),
        (Axis::Horizontal, false) => Offset::new(1., 300.),
    };
    scene.pointer_at(PointerPhase::Move, inside);
    scene.frame();
    scene.advance(1000);
    assert_eq!(
        scene.scroll.offset(),
        starting,
        "inside is not a drag past the edge"
    );
    let outside = match (axis, forward) {
        (Axis::Vertical, true) => Offset::new(800., 620.),
        (Axis::Vertical, false) => Offset::new(0., -20.),
        (Axis::Horizontal, true) => Offset::new(820., 600.),
        (Axis::Horizontal, false) => Offset::new(-10., 0.),
    };
    scene.pointer_at(PointerPhase::Move, outside);
    scene.frame();
    let mut previous = scene.scroll.offset();
    for _ in 0..2 {
        scene.advance(1000);
        let offset = scene.scroll.offset();
        assert!(
            if forward {
                offset > previous
            } else {
                offset < previous
            },
            "{axis:?} forward={forward}: a stationary drag past the viewport must continue scrolling; {previous} -> {offset}",
        );
        previous = offset;
        scene.frame();
    }
    let expected_endpoint = if forward { max } else { 0. };
    for _ in 0..250 {
        if scene.scroll.offset() == expected_endpoint {
            break;
        }
        scene.advance(1000);
    }
    assert_eq!(scene.scroll.offset(), expected_endpoint);
    if forward {
        let final_visible_checks = if axis == Axis::Vertical { 4 } else { 3 };
        for index in count - final_visible_checks..count {
            scene.expect(index as u64, Some((0, format!("Item {index}").len())));
        }
    } else {
        let first_visible_checks = if axis == Axis::Vertical { 4 } else { 3 };
        for index in 0..first_visible_checks {
            scene.expect(index, Some((6, 0)));
        }
    }
    scene.pointer_at(PointerPhase::Up, outside);
    scene.frame();
    scene.advance(1000);
    assert_eq!(
        scene.scroll.offset(),
        expected_endpoint,
        "release stops edge motion"
    );
}

#[test]
fn vertical_selection_reaches_the_end_when_held_below_the_viewport() {
    verify_drag_past_list_edge(Axis::Vertical, true);
}

#[test]
fn vertical_selection_reaches_the_beginning_when_held_above_the_viewport() {
    verify_drag_past_list_edge(Axis::Vertical, false);
}

#[test]
fn horizontal_selection_reaches_the_end_when_held_right_of_the_viewport() {
    verify_drag_past_list_edge(Axis::Horizontal, true);
}

#[test]
fn horizontal_selection_reaches_the_beginning_when_held_left_of_the_viewport() {
    verify_drag_past_list_edge(Axis::Horizontal, false);
}

#[test]
fn a_selected_lazy_row_restores_its_range_after_leaving_the_viewport_in_both_directions() {
    let mut scene = ListSelection::mount_with(Axis::Vertical, 100, 48.);
    assert!(scene.scroll.jump_to(2000.));
    scene.frame();
    scene.pointer_at(PointerPhase::Down, scene.caret(50, 2, 0.));
    scene.frame();
    scene.drag(50, 4, 0.);
    scene.pointer_at(PointerPhase::Up, scene.caret(50, 4, 0.));
    scene.frame();
    scene.expect(50, Some((2, 4)));
    let retained = scene.item(50);

    for offset in [0., 4000.] {
        assert!(scene.scroll.jump_to(offset));
        scene.frame();
        if let Some(item) = scene.runtime.tree().element_with_key(&50_u64.into()) {
            let bounds = scene.runtime.tree().element_bounds(item);
            assert!(
                bounds
                    .is_none_or(|rect| rect.origin.y + rect.size.height <= 0.
                        || rect.origin.y >= SIZE.height),
                "item 50 should be outside the viewport"
            );
        }
        assert!(scene.scroll.jump_to(2000.));
        scene.frame();
        assert_eq!(scene.item(50), retained);
        scene.expect(50, Some((2, 4)));
    }

    assert!(
        scene
            .runtime
            .tree_mut()
            .selectable_text_clear_selection(retained)
    );
    scene.frame();
    assert!(scene.scroll.jump_to(0.));
    scene.frame();
    assert!(
        scene
            .runtime
            .tree()
            .element_with_key(&50_u64.into())
            .is_none()
    );
}

#[test]
fn never_scrollable_physics_leaves_read_only_selection_in_place() {
    let scroll = ScrollController::new();
    let content = list(Axis::Vertical, 100, 48., scroll.clone(), false)
        .physics(ScrollPhysics::NEVER_SCROLLABLE);
    let mut scene = ListSelection::mount_scene(content, scroll);
    scene.press(1);
    let outside = Offset::new(800., 640.);
    scene.pointer_at(PointerPhase::Move, outside);
    for millis in [8, 1000, 1000] {
        scene.advance(millis);
        assert_eq!(scene.scroll.offset(), 0.);
    }
    scene.pointer_at(PointerPhase::Up, outside);
    scene.frame();
    assert_eq!(scene.scroll.offset(), 0.);
}

#[test]
fn selecting_text_past_a_snapping_page_does_not_flip_the_page() {
    let pager = PageController::new();
    let pages = PageView::new((0..5).map(|index| {
        Center::new(Widget::from(Text::new(format!("Page {index}"))).with_key(index as u64))
    }))
    .controller(pager.clone());
    let mut scene = ListSelection::mount_scene(pages, ScrollController::new());
    scene.press(1);
    assert_eq!(pager.page(), Some(0.));
    let past = Offset::new(840., 600.);
    scene.pointer_at(PointerPhase::Move, past);
    scene.frame();
    scene.advance(1000);
    assert_eq!(pager.page(), Some(0.));
    assert!(
        scene
            .runtime
            .tree()
            .retained_paragraph_selections(scene.item(0))
            .iter()
            .any(|range| !range.is_collapsed())
    );
    scene.pointer_at(PointerPhase::Up, past);
    scene.advance(50);
    assert_eq!(pager.page(), Some(0.));
}

fn nested_list_scrolls_without_turning_a_snapping_page(axis: Axis) {
    let pager = PageController::new();
    let scroll = ScrollController::new();
    let list = list(axis, 100, 90., scroll.clone(), true);
    let pages = PageView::new([
        Widget::from(list),
        Widget::from(Center::new(Text::new("Second page"))),
    ])
    .scroll_direction(axis)
    .controller(pager.clone());
    let mut scene = ListSelection::mount_scene(pages, scroll);
    assert_eq!(scene.scroll.offset(), 0.);
    assert_eq!(pager.page(), Some(0.));
    scene.press(1);
    let outside = if axis == Axis::Vertical {
        Offset::new(400., 640.)
    } else {
        Offset::new(840., 300.)
    };
    scene.pointer_at(PointerPhase::Move, outside);
    scene.frame();
    scene.advance(1000);
    assert!(scene.scroll.offset() > 0.);
    assert_eq!(pager.page(), Some(0.));
    scene.pointer_at(PointerPhase::Up, outside);
    scene.advance(1000);
    assert_eq!(pager.page(), Some(0.));
}

#[test]
fn a_same_axis_vertical_list_scrolls_without_turning_its_parent_page() {
    nested_list_scrolls_without_turning_a_snapping_page(Axis::Vertical);
}

#[test]
fn a_same_axis_horizontal_list_scrolls_without_turning_its_parent_page() {
    nested_list_scrolls_without_turning_a_snapping_page(Axis::Horizontal);
}

#[test]
fn a_plain_horizontal_list_keeps_selection_edge_scrolling_enabled() {
    let scroll = ScrollController::new();
    let list = list(Axis::Horizontal, 100, 90., scroll.clone(), true);
    let mut scene = ListSelection::mount_scene(list, scroll);
    scene.press(1);
    let outside = Offset::new(840., 600.);
    scene.pointer_at(PointerPhase::Move, outside);
    scene.frame();
    scene.advance(1000);
    assert!(scene.scroll.offset() > 0.);
    scene.pointer_at(PointerPhase::Up, outside);
    scene.frame();
}

#[test]
fn releasing_a_selection_drag_stops_mid_extent_edge_scrolling() {
    let mut scene = ListSelection::mount_with(Axis::Vertical, 100, 48.);
    scene.press(1);
    let outside = Offset::new(400., 620.);
    scene.pointer_at(PointerPhase::Move, outside);
    scene.frame();
    scene.advance(100);
    let released = scene.scroll.offset();
    assert!(released > 0. && released < scene.scroll.max_offset());
    scene.pointer_at(PointerPhase::Up, outside);
    scene.advance(33);
    scene.advance(33);
    let stopped = scene.scroll.offset();
    assert!((0. ..=20.).contains(&(stopped - released)));
    assert!(stopped > 0. && stopped < scene.scroll.max_offset());
    scene.advance(100);
    assert_eq!(scene.scroll.offset(), stopped);
    scene.advance(300);
    assert_eq!(scene.scroll.offset(), stopped);
}

#[test]
fn canceling_a_mouse_selection_drag_stops_edge_scrolling_and_clears_the_range() {
    use std::{cell::RefCell, rc::Rc};

    let scroll = ScrollController::new();
    let selection = SelectionAreaController::new();
    let changes = Rc::new(RefCell::new(Vec::new()));
    selection.set_selection_changed_listener({
        let changes = changes.clone();
        move |content| {
            changes
                .borrow_mut()
                .push(content.map(|value| value.plain_text))
        }
    });
    let region = SelectableRegion::new(list(Axis::Vertical, 100, 48., scroll.clone(), false))
        .controller(selection.clone());
    let mut scene = ListSelection::mount_region(region, scroll, selection);
    scene.press(1);
    let outside = Offset::new(400., 620.);
    scene.pointer_at(PointerPhase::Move, outside);
    scene.frame();
    scene.advance(100);
    let before = scene.scroll.offset();
    let selected = scene.selection.selected_text();
    assert!(before > 0. && before < scene.scroll.max_offset());
    assert!(selected.starts_with("em 0"), "{selected:?}");
    changes.borrow_mut().clear();

    scene.pointer_at(PointerPhase::Cancel, outside);
    scene.advance(33);
    scene.advance(33);
    let stopped = scene.scroll.offset();
    assert!((0. ..=20.).contains(&(stopped - before)));
    assert_eq!(scene.selection.selection().range, None);
    assert_eq!(&*changes.borrow(), &[None]);
    changes.borrow_mut().clear();
    scene.advance(100);
    scene.advance(300);
    assert_eq!(scene.scroll.offset(), stopped);
    assert!(changes.borrow().is_empty());

    let next = scene.caret(4, 2, 0.);
    scene.pointer_at(PointerPhase::Down, next);
    scene.pointer_at(PointerPhase::Up, next);
    scene.frame();
    assert!(scene.selection.selected_text().is_empty());
    scene.expect(4, Some((2, 2)));
    assert_eq!(&*changes.borrow(), &[Some(String::new())]);
    assert_eq!(scene.scroll.offset(), stopped);
}

fn check_keyboard_selection(axis: Axis, reverse: bool, platform: TargetPlatform) {
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH") else {
        return;
    };
    const FONT: &str = "Pinned scroll selection Ahem";
    incular_text::register_application_font_as(FONT, std::fs::read(path).unwrap());
    let style = TextStyle::new()
        .font_family(FONT)
        .font_size(48.)
        .line_height_absolute(48.);
    let scroll = ScrollController::new();
    let list = ListView::builder(100, move |index| {
        Widget::from(Text::new(format!("Item {index}")).style(style.clone())).with_key(index as u64)
    })
    .scroll_direction(axis)
    .reverse(reverse)
    .item_extent(if axis == Axis::Vertical { 48. } else { 288. })
    .controller(scroll.clone());
    let mut scene = ListSelection::mount_scene(list, scroll);
    scene.runtime.set_text_target_platform(platform);
    let expect = |scene: &ListSelection, index, start, end, offset| {
        let ranges = scene
            .runtime
            .tree()
            .retained_paragraph_selections(scene.item(index));
        assert_eq!(
            ranges.len(),
            1,
            "{axis:?} reverse={reverse} {platform:?}, item {index}"
        );
        let range = ranges[0].range();
        assert_eq!(
            (range.start, range.end),
            (start, end),
            "{axis:?} reverse={reverse} {platform:?}, item {index}"
        );
        assert_eq!(
            scene.scroll.offset(),
            offset,
            "{axis:?} reverse={reverse} {platform:?}, item {index}"
        );
    };
    let (start_item, base, extent, expected_steps): SelectionCase = match (axis, reverse) {
        (Axis::Vertical, false) => (
            9,
            2,
            4,
            &[
                (10, 0, 4, 0.),
                (11, 0, 4, 0.),
                (12, 0, 4, 24.),
                (13, 0, 4, 72.),
            ],
        ),
        (Axis::Vertical, true) => (
            9,
            2,
            4,
            &[
                (10, 2, 7, 0.),
                (11, 2, 7, 0.),
                (12, 2, 7, 24.),
                (13, 2, 7, 72.),
            ],
        ),
        (Axis::Horizontal, false) => (2, 0, 1, &[(2, 0, 6, 64.), (3, 0, 6, 352.)]),
        (Axis::Horizontal, true) => (1, 5, 4, &[(1, 0, 5, 0.), (2, 0, 6, 64.), (3, 0, 6, 352.)]),
    };
    scene.pointer_at(PointerPhase::Down, scene.caret(start_item, base, 5.));
    scene.frame();
    scene.drag(start_item, extent, 5.);
    scene.frame();
    scene.pointer_at(PointerPhase::Up, scene.caret(start_item, extent, 5.));
    scene.frame();
    expect(&scene, start_item, base.min(extent), base.max(extent), 0.);

    let (named, code) = if reverse {
        (NamedKey::ArrowUp, Code::ArrowUp)
    } else {
        (NamedKey::ArrowDown, Code::ArrowDown)
    };
    for &(item, start, end, offset) in expected_steps {
        let mut event = KeyboardEvent::key_down(KeyboardKey::Named(named), code);
        event.modifiers = Modifiers::SHIFT;
        let _ = scene
            .runtime
            .handle_input_at(InputEvent::Key(event), scene.now);
        scene.frame();
        expect(&scene, item, start, end, offset);
    }
}

fn check_keyboard_selection_platforms(axis: Axis, reverse: bool) {
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        check_keyboard_selection(axis, reverse, platform);
    }
}

#[test]
fn keyboard_selection_reveals_vertical_rows_at_the_exact_flutter_offsets() {
    check_keyboard_selection_platforms(Axis::Vertical, false);
}

#[test]
fn keyboard_selection_reveals_reversed_vertical_rows_at_the_exact_flutter_offsets() {
    check_keyboard_selection_platforms(Axis::Vertical, true);
}

#[test]
fn keyboard_selection_reveals_horizontal_items_at_the_exact_flutter_offsets() {
    check_keyboard_selection_platforms(Axis::Horizontal, false);
}

#[test]
fn keyboard_selection_reveals_reversed_horizontal_items_at_the_exact_flutter_offsets() {
    check_keyboard_selection_platforms(Axis::Horizontal, true);
}

fn copy_offscreen_rows(platform: TargetPlatform) {
    use incular_platform::{MemoryClipboard, TransferFormat, TransferReadRequest};

    let scroll = ScrollController::new();
    let focus = FocusNode::new();
    let selection = SelectionAreaController::new();
    let region = SelectableRegion::new(list(Axis::Vertical, 100, 48., scroll.clone(), false))
        .focus_node(focus.clone())
        .controller(selection.clone());
    let mut scene = ListSelection::mount_region(region, scroll, selection);
    scene.runtime.set_text_target_platform(platform);
    scene
        .runtime
        .set_clipboard(Box::<MemoryClipboard>::default());
    focus.request_focus();
    scene.frame();
    assert!(focus.has_focus());

    scene.press(1);
    scene.drag(1, 2, 5.);
    scene.finish(1, 2, 5.);
    scene.expect(0, Some((2, 6)));
    scene.expect(1, Some((0, 2)));

    assert!(scene.scroll.jump_to(1000.));
    scene.frame();
    for item in [0, 1] {
        if let Some(id) = scene.runtime.tree().element_with_key(&(item as u64).into()) {
            assert!(scene.runtime.tree().element_bounds(id).is_none_or(|rect| {
                rect.origin.y + rect.size.height <= 0. || rect.origin.y >= SIZE.height
            }));
        }
    }

    let mut event = KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Unidentified), Code::KeyC);
    event.modifiers = if matches!(platform, TargetPlatform::Ios | TargetPlatform::MacOs) {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    };
    let _ = scene
        .runtime
        .handle_input_at(InputEvent::Key(event), scene.now);
    let clipboard = scene
        .runtime
        .read_clipboard(TransferReadRequest::format(TransferFormat::PlainText))
        .unwrap();
    assert_eq!(
        clipboard.plain_text_value().unwrap().as_deref(),
        Some("em 0It"),
        "{platform:?}"
    );
}

#[test]
fn apple_shortcuts_copy_exact_text_while_both_selected_rows_are_offscreen() {
    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        copy_offscreen_rows(platform);
    }
}

#[test]
fn other_platform_shortcuts_copy_exact_text_while_both_selected_rows_are_offscreen() {
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Windows,
        TargetPlatform::Linux,
        TargetPlatform::Fuchsia,
    ] {
        copy_offscreen_rows(platform);
    }
}

#[test]
fn a_ten_pixel_viewport_still_scrolls_during_mouse_selection() {
    let scroll = ScrollController::new();
    let viewport =
        SizedBox::new()
            .height(10.)
            .child(list(Axis::Vertical, 100, 48., scroll.clone(), false));
    let mut scene = ListSelection::mount_scene(Align::new(Alignment::TOP_LEFT, viewport), scroll);
    scene.press(1);
    assert_eq!(scene.scroll.offset(), 0.);
    let past = Offset::new(800., 30.);
    scene.pointer_at(PointerPhase::Move, past);
    scene.frame();
    let previous = scene.scroll.offset();
    scene.advance(100);
    assert!(scene.scroll.offset() > previous);
    let previous = scene.scroll.offset();
    scene.advance(100);
    assert!(scene.scroll.offset() > previous);
    scene.pointer_at(PointerPhase::Up, past);
    scene.advance(1000);
    let stopped = scene.scroll.offset();
    scene.advance(1000);
    assert_eq!(scene.scroll.offset(), stopped);
}

#[test]
fn a_drag_across_a_list_started_outside_selects_visible_rows_but_never_scrolls_it() {
    let scroll = ScrollController::new();
    let inner = ListView::builder(100, |index| {
        Widget::from(
            Text::new(format!("Inner item {index}")).style(TextStyle::new().font_size(20.)),
        )
        .with_key((index + 2) as u64)
    })
    .item_extent(48.)
    .controller(scroll.clone());
    let outer_label = |index: u64| {
        Widget::from(Text::new(format!("Item {index}")).style(TextStyle::new().font_size(20.)))
            .with_key(index)
    };
    let body = Column::new([
        outer_label(0),
        Widget::from(SizedBox::new().height(400.).child(inner)),
        outer_label(1),
    ]);
    let mut scene = ListSelection::mount_scene(body, scroll);
    assert!(scene.scroll.jump_to(1000.));
    scene.frame();
    scene.press(1);
    scene.drag(1, 2, 5.);
    scene.advance(1000);
    scene.pointer_at(PointerPhase::Up, scene.caret(1, 2, 5.));
    scene.frame();
    scene.expect(0, Some((2, 6)));
    scene.expect(1, Some((0, 2)));
    scene.expect(22, Some((0, 13)));
    assert_eq!(scene.scroll.offset(), 1000.);
}

fn touch_pointer(scene: &mut ListSelection, phase: PointerPhase, position: Offset) {
    let _ = scene.runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 1,
            kind: PointerDeviceKind::Touch,
            buttons: if matches!(phase, PointerPhase::Up | PointerPhase::Cancel) {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                .then_some(PRIMARY_POINTER_BUTTON),
            phase,
            position,
            sample: Default::default(),
        },
        scene.now,
    );
}

#[test]
fn canceling_a_touch_long_press_keeps_the_selected_word() {
    use std::{cell::RefCell, rc::Rc};

    let text =
        Widget::from(Text::new("Item zero").style(TextStyle::new().font_size(20.))).with_key(0_u64);
    let mut scene = ListSelection::mount_scene(
        Align::new(Alignment::TOP_LEFT, text),
        ScrollController::new(),
    );
    scene
        .runtime
        .set_text_target_platform(TargetPlatform::Android);
    let changes = Rc::new(RefCell::new(Vec::new()));
    scene.selection.set_selection_changed_listener({
        let changes = changes.clone();
        move |content| {
            changes
                .borrow_mut()
                .push(content.map(|value| value.plain_text))
        }
    });
    let at = scene.caret(0, 2, 10.);
    touch_pointer(&mut scene, PointerPhase::Down, at);
    scene.advance(500);
    assert_eq!(scene.selection.selected_text(), "Item");
    let range = scene.selection.selection().range;
    assert!(range.is_some());
    changes.borrow_mut().clear();

    touch_pointer(&mut scene, PointerPhase::Cancel, at);
    scene.advance(400);
    assert_eq!(scene.selection.selection().range, range);
    assert_eq!(scene.selection.selected_text(), "Item");
    assert!(changes.borrow().is_empty());
}

#[test]
fn holding_in_empty_scroll_padding_then_dragging_to_text_does_not_crash() {
    let scroll = ScrollController::new();
    let label = Widget::from(Text::new("Some selectable text children")).with_key(0_u64);
    let view = SingleChildScrollView::new(label)
        .padding(EdgeInsets::all(50.))
        .controller(scroll.clone());
    let mut scene = ListSelection::mount_scene(view, scroll);
    scene
        .runtime
        .set_text_target_platform(TargetPlatform::Android);
    let padding = Offset::new(20., 20.);
    let text = scene.runtime.tree().element_bounds(scene.item(0)).unwrap();
    let target = text.origin + Offset::new(text.size.width / 2., text.size.height / 2.);
    touch_pointer(&mut scene, PointerPhase::Down, padding);
    scene.advance(500);
    touch_pointer(&mut scene, PointerPhase::Move, target);
    scene.frame();
    touch_pointer(&mut scene, PointerPhase::Up, target);
    scene.advance(1000);
    assert!(scene.runtime.tree().element_exists(scene.item(0)));
}

#[test]
fn a_long_press_in_padding_can_first_move_past_the_scroll_edge() {
    let scroll = ScrollController::new();
    let content =
        "Some selectable text children that is long enough to make it scrollable \n".repeat(20);
    let view =
        SingleChildScrollView::new(Text::new(content).style(TextStyle::new().font_size(20.)))
            .padding(EdgeInsets::only(0., 50., 0., 0.))
            .controller(scroll.clone());
    let viewport = Align::new(
        Alignment::TOP_LEFT,
        SizedBox::new().height(200.).child(view),
    );
    let mut scene = ListSelection::mount_scene(viewport, scroll);
    scene
        .runtime
        .set_text_target_platform(TargetPlatform::Android);
    assert_eq!(scene.scroll.offset(), 0.);
    let past = Offset::new(50., 300.);
    let down = Offset::new(50., 20.);
    // A short tap on blank padding must not focus/select a paragraph,
    // even after waiting past the former contact's long-press deadline.
    touch_pointer(&mut scene, PointerPhase::Down, down);
    scene.advance(100);
    touch_pointer(&mut scene, PointerPhase::Up, down);
    scene.advance(500);
    assert!(scene.selection.selected_text().is_empty());
    assert!(scene.runtime.focused_element().is_none());
    assert_eq!(scene.scroll.offset(), 0.);

    touch_pointer(&mut scene, PointerPhase::Down, down);
    scene.advance(500);
    assert!(
        !scene.selection.selected_text().is_empty(),
        "long press inside padding resolves to an actual selectable word"
    );
    touch_pointer(&mut scene, PointerPhase::Move, past);
    scene.frame();
    for _ in 0..3 {
        scene.advance(50);
    }
    let before_release = scene.scroll.offset();
    assert!(before_release > 0. && before_release < scene.scroll.max_offset());
    touch_pointer(&mut scene, PointerPhase::Up, past);
    scene.advance(100);
    let settled = scene.scroll.offset();
    assert!((0. ..=20.).contains(&(settled - before_release)));
    scene.advance(1000);
    assert_eq!(scene.scroll.offset(), settled);
}

fn select_all_in_visible_lazy_list(platform: TargetPlatform) {
    let scroll = ScrollController::new();
    let focus = FocusNode::new();
    let selection = SelectionAreaController::new();
    let region = SelectableRegion::new(list(Axis::Vertical, 100, 48., scroll.clone(), false))
        .focus_node(focus.clone())
        .controller(selection.clone());
    let mut scene = ListSelection::mount_region(region, scroll, selection);
    scene.runtime.set_text_target_platform(platform);
    focus.request_focus();
    scene.frame();
    assert!(focus.has_focus());
    let mut event = KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Unidentified), Code::KeyA);
    event.modifiers = if matches!(platform, TargetPlatform::Ios | TargetPlatform::MacOs) {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    };
    let _ = scene
        .runtime
        .handle_input_at(InputEvent::Key(event), scene.now);
    scene.frame();
    for index in 0..13 {
        scene.expect(index, Some((0, format!("Item {index}").len())));
    }
    // Prefetch is allowed, but a non-visible row must not enter the viewport.
    if let Some(id) = scene.runtime.tree().element_with_key(&13_u64.into()) {
        assert!(scene.runtime.tree().element_bounds(id).unwrap().origin.y >= SIZE.height);
    }
    assert_eq!(scene.scroll.offset(), 0.);
}

#[test]
fn apple_select_all_covers_every_visible_lazy_row() {
    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        select_all_in_visible_lazy_list(platform);
    }
}

#[test]
fn non_apple_select_all_covers_every_visible_lazy_row() {
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Windows,
        TargetPlatform::Linux,
        TargetPlatform::Fuchsia,
    ] {
        select_all_in_visible_lazy_list(platform);
    }
}

#[test]
fn nested_lazy_viewports_keep_selected_rows_when_both_scroll_away() {
    let inner = ScrollController::new();
    let outer = ScrollController::new();
    let view = ListView::builder(100, {
        let inner = inner.clone();
        move |index| {
            if index == 2 {
                Widget::from(
                    SizedBox::new().height(700.).child(
                        ListView::builder(100, |index| {
                            Widget::from(
                                Text::new(format!("Iteminner {index}"))
                                    .style(TextStyle::new().font_size(20.)),
                            )
                            .with_key(1000 + index as u64)
                        })
                        .item_extent(48.)
                        .controller(inner.clone()),
                    ),
                )
            } else {
                Text::new(format!("Item {index}")).into()
            }
        }
    })
    .item_extent_builder(|i| if i == 2 { 700. } else { 48. })
    .controller(outer.clone());
    let mut scene = ListSelection::mount_scene(view, outer.clone());
    assert!(inner.jump_to(1000.));
    scene.frame();
    let first = scene.item(1023);
    let second = scene.item(1024);
    let p = scene.caret(1023, 2, 5.);
    scene.pointer_at(PointerPhase::Down, p);
    scene.frame();
    scene.drag(1024, 2, 5.);
    let p = scene.caret(1024, 2, 5.);
    scene.pointer_at(PointerPhase::Up, p);
    scene.frame();
    scene.expect(1023, Some((2, 12)));
    scene.expect(1024, Some((0, 2)));

    assert!(inner.jump_to(2000.));
    scene.frame();
    assert!(outer.jump_to(2000.));
    scene.frame();
    assert!(outer.jump_to(0.));
    scene.frame();
    assert_eq!(inner.offset(), 2000.);
    assert!(inner.jump_to(1000.));
    scene.frame();
    assert_eq!((scene.item(1023), scene.item(1024)), (first, second));
    scene.expect(1023, Some((2, 12)));
    scene.expect(1024, Some((0, 2)));
}

fn drag_selection_handle_through_viewport(start: bool, until_end: bool) {
    let scroll = ScrollController::new();
    let selection = SelectionAreaController::new();
    let region = SelectableRegion::new(list(Axis::Vertical, 100, 48., scroll.clone(), false))
        .controller(selection.clone())
        .selection_handle_builder(|_, handle| {
            let rect = handle.rect();
            let key = match handle.handle_type {
                SelectionHandleType::Left => "start selection handle",
                SelectionHandleType::Right => "end selection handle",
                SelectionHandleType::Collapsed => "collapsed selection handle",
            };
            Widget::from(
                Positioned::new(SizedBox::from_size(rect.size))
                    .left(rect.origin.x)
                    .top(rect.origin.y),
            )
            .with_key(key)
        });
    let mut scene = ListSelection::mount_region(region, scroll, selection);
    scene
        .runtime
        .set_text_target_platform(TargetPlatform::Android);
    let word = scene.caret(0, 2, 5.);
    touch_pointer(&mut scene, PointerPhase::Down, word);
    scene.advance(500);
    touch_pointer(&mut scene, PointerPhase::Up, word);
    for _ in 0..3 {
        scene.advance(160);
    }
    scene.expect(0, Some((0, 4)));
    let handles = scene
        .runtime
        .tree()
        .selectable_region_handles_state(scene.item(0))
        .unwrap()
        .handles()
        .unwrap();
    let grab = if start {
        handles.start
    } else {
        handles.end.unwrap()
    }
    .anchor;
    let key = if start {
        "start selection handle"
    } else {
        "end selection handle"
    };
    assert!(scene.runtime.tree().element_with_key(&key.into()).is_some());
    touch_pointer(&mut scene, PointerPhase::Down, grab);
    assert_eq!(scene.scroll.offset(), 0.);
    touch_pointer(&mut scene, PointerPhase::Move, Offset::new(400., 599.));
    scene.advance(100);
    assert_eq!(
        scene.scroll.offset(),
        0.,
        "a handle still inside the viewport does not scroll"
    );

    let past = Offset::new(800., 640.);
    touch_pointer(&mut scene, PointerPhase::Move, past);
    scene.frame();
    for _ in 0..2 {
        let previous = scene.scroll.offset();
        scene.advance(1000);
        assert!(
            scene.scroll.offset() > previous,
            "handle must drive the list while held outside; {previous} -> {}",
            scene.scroll.offset()
        );
        scene.frame();
    }
    if until_end {
        for _ in 0..250 {
            if scene.scroll.offset() == 4200. {
                break;
            }
            scene.advance(1000);
        }
        assert_eq!(scene.scroll.offset(), 4200.);
        for row in 96..100 {
            scene.expect(row, Some((0, 7)));
        }
    }
    let before_release = scene.scroll.offset();
    if !until_end {
        assert!(before_release < scene.scroll.max_offset());
    }
    touch_pointer(&mut scene, PointerPhase::Up, past);
    scene.frame();
    scene.advance(1000);
    let settled = scene.scroll.offset();
    assert!((0. ..=20.).contains(&(settled - before_release)));
    scene.advance(1000);
    assert_eq!(scene.scroll.offset(), settled);
}

#[test]
fn dragging_the_end_handle_reaches_and_selects_the_last_row() {
    drag_selection_handle_through_viewport(false, true);
}

#[test]
fn releasing_the_start_handle_stops_the_viewport_mid_extent() {
    drag_selection_handle_through_viewport(true, false);
}

#[test]
fn releasing_the_end_handle_stops_the_viewport_mid_extent() {
    drag_selection_handle_through_viewport(false, false);
}

fn check_selected_middle_rows_retained(mut scene: ListSelection) {
    scene.press(1);
    scene.drag(0, 4, 0.);
    scene.frame();
    scene.drag(3, 3, 0.);
    scene.finish(3, 3, 0.);
    let spans = [(2, 6), (0, 6), (0, 6), (0, 3)];
    let original: [_; 4] = std::array::from_fn(|index| scene.item(index as u64));
    for (index, span) in spans.into_iter().enumerate() {
        scene.expect(index as u64, Some(span));
    }
    let expected_text = "em 0Item 1Item 2Ite";
    assert_eq!(scene.selection.selected_text(), expected_text);
    let unselected = scene.item(4);

    assert!(scene.scroll.jump_to(1500.));
    scene.frame();
    assert!(!scene.runtime.tree().element_exists(unselected));
    for (index, id) in original.into_iter().enumerate() {
        assert_eq!(
            scene
                .runtime
                .tree()
                .element_with_key(&(index as u64).into()),
            Some(id),
            "selected Item {index} unmounted while outside the cache"
        );
    }
    assert_eq!(scene.selection.selected_text(), expected_text);
    let tree = scene.runtime.tree();
    for index in 0..original.len() {
        let point = Offset::new(20., 48. * index as f32 + 6.);
        let hit = tree
            .hit_test(point)
            .and_then(|id| tree.element_for_render(id));
        assert!(hit.is_none_or(|id| !original.contains(&id)));
    }

    assert!(scene.scroll.jump_to(0.));
    scene.frame();
    for (index, span) in spans.into_iter().enumerate() {
        assert_eq!(scene.item(index as u64), original[index]);
        scene.expect(index as u64, Some(span));
    }
    assert_eq!(scene.selection.selected_text(), expected_text);

    assert!(scene.scroll.jump_to(1500.));
    scene.frame();
    assert!(
        scene
            .runtime
            .tree_mut()
            .selectable_text_clear_selection(original[0])
    );
    scene.frame();
    assert_eq!(scene.scroll.offset(), 1500.);
    assert!(scene.selection.selected_text().is_empty());
    assert!(
        original
            .into_iter()
            .all(|id| !scene.runtime.tree().element_exists(id)),
        "clearing the selection must release parked rows without scrolling again"
    );
}

#[test]
fn selected_middle_rows_survive_scrolling_out_and_return() {
    check_selected_middle_rows_retained(ListSelection::mount_with(Axis::Vertical, 50, 48.));
}

#[test]
fn selected_middle_cells_survive_scrolling_out_of_a_two_axis_viewport() {
    use incular_widgets::{CacheExtentStyle, TwoDimensionalChildDelegate, TwoDimensionalViewport};

    let scroll = ScrollController::new();
    let delegate = TwoDimensionalChildDelegate::new(50, 1, |vicinity| {
        let index = vicinity.y_index;
        let text =
            Widget::from(Text::new(format!("Item {index}")).style(TextStyle::new().font_size(20.)))
                .with_key(index as u64);
        Some(Align::new(Alignment::TOP_LEFT, text).into())
    });
    let mut grid = TwoDimensionalViewport::new(
        delegate,
        ScrollController::new(),
        scroll.clone(),
        48.,
        SIZE.width,
    );
    grid.set_cache_extent(0., CacheExtentStyle::Pixels);
    check_selected_middle_rows_retained(ListSelection::mount_scene(grid, scroll));
}

#[test]
fn long_edge_drag_releases_parked_rows_when_the_range_contracts() {
    const ROWS: u64 = 64;
    let mut scene = ListSelection::mount_with(Axis::Vertical, ROWS as usize, 48.);
    let live_rows = |scene: &ListSelection| {
        (0..ROWS)
            .filter(|&row| scene.runtime.tree().element_with_key(&row.into()).is_some())
            .count()
    };
    let initial = live_rows(&scene);
    assert!((12..32).contains(&initial));
    let wall_start = std::time::Instant::now();
    let anchor = scene.item(0);
    scene.press(1);
    scene.drag(0, 4, 0.);
    scene.frame();

    let bottom = Offset::new(800., 620.);
    scene.pointer_at(PointerPhase::Move, bottom);
    let max = scene.scroll.max_offset();
    for _ in 0..200 {
        if scene.scroll.offset() == max {
            break;
        }
        scene.advance(1000);
    }
    assert_eq!(scene.scroll.offset(), max);
    assert_eq!(live_rows(&scene), ROWS as usize);
    assert_eq!(anchor, scene.item(0));
    assert!(
        scene.selection.selected_text().contains("Item 31"),
        "a parked interior row remains in the copied content"
    );
    scene.expect(31, Some((0, 7)));

    let top = Offset::new(0., -20.);
    scene.pointer_at(PointerPhase::Move, top);
    for _ in 0..200 {
        if scene.scroll.offset() == 0. {
            break;
        }
        scene.advance(1000);
    }
    assert_eq!(scene.scroll.offset(), 0.);
    scene.drag(2, 4, 0.);
    scene.finish(2, 4, 0.);
    scene.frame();
    assert_eq!(live_rows(&scene), initial);
    assert_eq!(anchor, scene.item(0));
    assert_eq!(scene.selection.selected_text(), "em 0Item 1Item");
    assert!(
        scene
            .runtime
            .tree()
            .element_with_key(&31_u64.into())
            .is_none(),
        "contracting the selection releases an already parked row"
    );

    assert!(
        scene
            .runtime
            .tree_mut()
            .selectable_text_clear_selection(anchor)
    );
    assert!(scene.scroll.jump_to(max));
    scene.frame();
    assert!(scene.selection.selected_text().is_empty());
    assert!(!scene.runtime.tree().element_exists(anchor));
    let cleared = live_rows(&scene);
    assert!(cleared < 32);
    eprintln!(
        "retained lazy rows: initial {initial}, extended {ROWS}, contracted {initial}, cleared {cleared}; elapsed {:?}",
        wall_start.elapsed()
    );
}

#[test]
fn moving_region_keeps_the_same_keyboard_column() {
    use incular_widgets::{SelectedContentRange, Transform};
    use std::{cell::Cell, rc::Rc};

    let Some(path) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    const FONT: &str = "FlutterTest moving selection region";
    incular_text::register_application_font_as(FONT, std::fs::read(path).unwrap());
    let text = Widget::from(
        Text::new("abcdefghi\njklmnopqr\nstuvwxyz0")
            .style(TextStyle::new().font_size(14.).font_family(FONT)),
    )
    .with_key("moving text");
    let selection = SelectionAreaController::new();
    let region = Widget::from(SelectableRegion::new(text).controller(selection.clone()))
        .with_key("moving region");
    let shift = Rc::new(Cell::new(0.));
    let revision = Rc::new(Cell::new(0));
    let moving = Widget::stateful_builder(revision.clone(), {
        let shift = shift.clone();
        move |_| {
            Transform::new(
                incular_core::Transform::translation(Offset::new(shift.get(), 0.)),
                region.clone(),
            )
            .into()
        }
    });
    let mut runtime = Runtime::new(
        Align::new(
            Alignment::TOP_LEFT,
            Directionality::new(TextDirection::Ltr, moving),
        )
        .into(),
    )
    .unwrap();
    runtime.set_text_target_platform(TargetPlatform::Linux);
    let mut scene = ListSelection {
        runtime,
        scroll: ScrollController::new(),
        selection,
        now: Instant::now(),
    };
    scene.frame();
    let paragraph = scene
        .runtime
        .tree()
        .element_with_key(&"moving text".into())
        .unwrap();
    let area = scene
        .runtime
        .tree()
        .element_with_key(&"moving region".into())
        .unwrap();
    scene.pointer_at(PointerPhase::Down, Offset::new(14., 7.));
    scene.frame();
    scene.pointer_at(PointerPhase::Move, Offset::new(42., 7.));
    scene.frame();
    scene.pointer_at(PointerPhase::Up, Offset::new(42., 7.));
    scene.frame();
    assert_eq!(
        scene.selection.selection().range,
        Some(SelectedContentRange::new(1, 3))
    );

    let down = |scene: &mut ListSelection| {
        let mut event =
            KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::ArrowDown), Code::ArrowDown);
        event.modifiers = Modifiers::SHIFT;
        let _ = scene
            .runtime
            .handle_input_at(InputEvent::Key(event), scene.now);
        scene.frame();
    };
    down(&mut scene);
    assert_eq!(
        scene.selection.selection().range,
        Some(SelectedContentRange::new(1, 13))
    );
    shift.set(28.);
    revision.set(1);
    scene.frame();
    assert_eq!(
        scene.runtime.tree().element_with_key(&"moving text".into()),
        Some(paragraph)
    );
    assert_eq!(
        scene
            .runtime
            .tree()
            .element_with_key(&"moving region".into()),
        Some(area)
    );
    assert_eq!(
        scene
            .runtime
            .tree()
            .element_bounds(paragraph)
            .unwrap()
            .origin
            .x,
        28.
    );
    down(&mut scene);
    assert_eq!(
        scene.selection.selection().range,
        Some(SelectedContentRange::new(1, 23))
    );
}
