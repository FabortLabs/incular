//! SingleChildScrollView keeps the whole non-lazy child's semantic extent.

use std::time::Duration;

use incular_config::{Axis, Constraints};
use incular_core::{Offset, Rect, Size, time::Instant};
use incular_runtime::Runtime;
use incular_semantics::{Role, SemanticActionKind, SemanticNodeId};
use incular_widgets::{
    Column, Directionality, ScrollController, Scrollable, Semantics, SingleChildScrollView,
    SizedBox, Text, TextDirection, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn frame(runtime: &mut Runtime, at: Instant) {
    runtime.run_frame_at(Constraints::tight(VIEW), at).unwrap();
}

#[test]
fn the_scroll_node_retains_all_thirty_tiles_and_updates_the_visibility_mask() {
    use SemanticActionKind::{ScrollDown, ScrollToOffset, ScrollUp};

    let controller = ScrollController::new();
    let content = Column::new((0..30).map(|index| {
        SizedBox::new()
            .height(200.)
            .child(Text::new(format!("Tile {index}")))
    }));
    let widget = SingleChildScrollView::new(content).controller(controller.clone());
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, widget).into()).unwrap();
    let start = Instant::now();
    let mut previous: Option<Vec<SemanticNodeId>> = None;
    for (stage, requested, actual, visible, up, down) in [
        (0, 0., 0., 0..3, true, false),
        (1, 3000., 3000., 15..18, true, true),
        (2, 6000., 5400., 27..30, false, true),
    ] {
        if stage > 0 {
            assert!(controller.jump_to(requested));
        }
        let phase = start + Duration::from_millis(100 * stage);
        frame(&mut runtime, phase);
        // Flutter pumps until its out-of-range jump has sprung back,
        // not just the first frame that exposes the overscrolled offset.
        for step in 1..=150 {
            if controller.offset() == actual as f32 {
                break;
            }
            frame(&mut runtime, phase + Duration::from_millis(16 * step));
        }
        let semantics = runtime.tree().semantics();
        let (_, scroll) = semantics
            .iter()
            .find(|(_, node)| node.role == Role::ScrollView)
            .unwrap();
        assert!(scroll.state.has_implicit_scrolling);
        assert_eq!(scroll.state.scroll_metrics.as_ref().unwrap().offset, actual);
        assert_eq!(scroll.supports_action(ScrollUp), up);
        assert_eq!(scroll.supports_action(ScrollDown), down);
        assert!(scroll.supports_action(ScrollToOffset));
        assert_eq!(
            scroll.children.len(),
            30,
            "{}",
            runtime.tree().semantics_debug_dump()
        );
        for (index, &id) in scroll.children.iter().enumerate() {
            let tile = semantics.node(id).unwrap();
            assert_eq!(
                tile.label.as_deref(),
                Some(format!("Tile {index}").as_str())
            );
            assert_eq!(tile.state.text_direction, Some(TextDirection::Ltr));
            assert_eq!(
                tile.state.hidden,
                !visible.contains(&index),
                "tile {index} at {actual}"
            );
        }
        if let Some(previous) = &previous {
            assert_eq!(
                previous, &scroll.children,
                "scrolling must not recreate tile nodes"
            );
        }
        previous = Some(scroll.children.clone());
    }
}

#[test]
fn vertical_and_horizontal_accessibility_bounds_keep_the_full_child_extent() {
    for axis in [Axis::Vertical, Axis::Horizontal] {
        let controller = ScrollController::new();
        let body: Widget = match axis {
            Axis::Vertical => SizedBox::new().height(10_000.).width(800.).into(),
            Axis::Horizontal => SizedBox::new().width(10_000.).height(600.).into(),
        };
        let labeled = Widget::from(Semantics::new(body).container(true).label("complete child"))
            .with_key("complete child");
        let viewport = SingleChildScrollView::new(labeled)
            .scroll_direction(axis)
            .controller(controller.clone());
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, viewport).into()).unwrap();
        let start = Instant::now();
        for (millis, pixels) in [(0, 0.), (100, 2000.)] {
            if millis != 0 {
                assert!(controller.jump_to(pixels));
            }
            frame(&mut runtime, start + Duration::from_millis(millis));
            let semantics = runtime.tree().semantics();
            let (_, label) = semantics
                .iter()
                .find(|(_, node)| node.label.as_deref() == Some("complete child"))
                .unwrap();
            // The projected accessibility rectangle is viewport-clipped
            // on purpose; the retained semantics clip spans the full child.
            assert_eq!(axis.main_extent(label.bounds.size), axis.main_extent(VIEW));
            assert!(!label.state.hidden);
            let tree = runtime.tree();
            let child = tree.element_with_key(&"complete child".into()).unwrap();
            let expected = match axis {
                Axis::Vertical => {
                    Rect::from_origin_size(Offset::new(0., -pixels), Size::new(800., 10_000.))
                }
                Axis::Horizontal => {
                    Rect::from_origin_size(Offset::new(-pixels, 0.), Size::new(10_000., 600.))
                }
            };
            assert_eq!(
                Scrollable::describe_semantics_clip(tree, child),
                Some(expected)
            );
        }
    }
}

#[test]
fn resizing_a_single_child_view_updates_hidden_tiles_without_scrolling_or_remounting() {
    let controller = ScrollController::new();
    let content = Column::new((0..5).map(|index| {
        SizedBox::new()
            .height(200.)
            .child(Text::new(format!("Resize tile {index}")))
    }));
    let viewport = SingleChildScrollView::new(content).controller(controller.clone());
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, viewport).into()).unwrap();
    let mut retained = None;
    for (height, visible_count) in [(600., 3), (400., 2), (600., 3)] {
        runtime
            .run_frame(Constraints::tight(Size::new(800., height)))
            .unwrap();
        assert_eq!(controller.offset(), 0.);
        let semantics = runtime.tree().semantics();
        let (_, scroll) = semantics
            .iter()
            .find(|(_, node)| node.role == Role::ScrollView)
            .unwrap();
        assert_eq!(scroll.children.len(), 5);
        if let Some(previous) = &retained {
            assert_eq!(previous, &scroll.children);
        }
        for (index, &id) in scroll.children.iter().enumerate() {
            let node = semantics.node(id).unwrap();
            assert_eq!(
                node.label.as_deref(),
                Some(format!("Resize tile {index}").as_str())
            );
            assert_eq!(
                node.state.hidden,
                index >= visible_count,
                "tile {index}, height {height}"
            );
        }
        retained = Some(scroll.children.clone());
    }
}
