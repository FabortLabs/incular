//! Mounted raw touch and semantic pane migration for both pinned header APIs.
use std::time::Duration;

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Rect, Size,
    time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, PinnedHeaderSliver, RawPointerEvent, ScrollController,
    SizedBox, Sliver, SliverList, SliverResizingHeader, SliverToBoxAdapter, Text, Viewport, Widget,
};

const SURFACE: Size = Size {
    width: 800.,
    height: 600.,
};

fn drag(runtime: &mut Runtime, pointer: u64, dy: f32, at: Instant) {
    let mut send = |phase, distance| {
        runtime.handle_raw_pointer_event(RawPointerEvent::new(
            pointer,
            1,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            Offset::new(400., 300. + distance),
            phase,
            at,
        ));
    };
    send(PointerPhase::Down, 0.);
    if dy.abs() > 20. {
        send(PointerPhase::Move, 20. * dy.signum());
    }
    send(PointerPhase::Move, dy);
    send(PointerPhase::Up, dy);
}

fn mount(resizing: bool, controller: &ScrollController) -> (Runtime, &'static str) {
    let label = if resizing {
        "header"
    } else {
        "PinnedHeaderSliver"
    };
    let header = Widget::from(Text::new(label)).with_key("header");
    let header: Box<dyn Sliver> = if resizing {
        Box::new(SliverResizingHeader::from_prototypes(
            SizedBox::new().height(300.).child(header),
            Some(SizedBox::new().height(300.).into()),
            None,
        ))
    } else {
        Box::new(PinnedHeaderSliver::new(header))
    };
    let content: [Box<dyn Sliver>; 3] = [
        Box::new(SliverToBoxAdapter::new(
            SizedBox::new()
                .height(100.)
                .child(Widget::from(Text::new("First child")).with_key("first")),
        )),
        header,
        Box::new(SliverList::builder(50, |index| {
            Text::new(format!("Item {index}"))
        })),
    ];
    (
        Runtime::new(
            Directionality::new(
                TextDirection::Ltr,
                CustomScrollView::new(content).controller(controller.clone()),
            )
            .into(),
        )
        .unwrap(),
        label,
    )
}

fn verify(resizing: bool) {
    let controller = ScrollController::new();
    let (mut runtime, label) = mount(resizing, &controller);
    let start = Instant::now();
    let surface = Constraints::tight(SURFACE);
    runtime.run_frame_at(surface, start).unwrap();
    let bounds = |runtime: &Runtime, key: &str| {
        let tree = runtime.tree();
        tree.element_bounds(tree.element_with_key(&key.into()).unwrap())
            .unwrap()
    };
    let first = bounds(&runtime, "first");
    assert_eq!(first.origin.y, 0.);
    assert_eq!(first.size.height, 100.);
    let mut stable_ids = None;
    let use_two_panes = Viewport::use_two_pane_semantics_tag();
    let exclude_from_scrolling = Viewport::exclude_from_scrolling_tag();
    let second_drag = if resizing { -300. } else { -20. };

    for (step, (distance, expected_offset, expected_y, pinned)) in [
        (0., 0., 100., false),
        (-100., 100., 0., false),
        (second_drag, 100. - second_drag, 0., true),
    ]
    .into_iter()
    .enumerate()
    {
        if step != 0 {
            let at = start + Duration::from_millis(step as u64 * 48);
            drag(&mut runtime, step as u64, distance, at);
            runtime.run_frame_at(surface, at).unwrap();
            runtime
                .run_frame_at(surface, at + Duration::from_millis(16))
                .unwrap();
        }
        assert_eq!(controller.offset(), expected_offset);
        let header_rect = bounds(&runtime, "header");
        assert_eq!(header_rect.origin.y, expected_y);
        if resizing {
            assert_eq!(
                header_rect,
                Rect::from_origin_size(Offset::new(0., expected_y), Size::new(800., 300.))
            );
        }
        let tree = runtime.tree().semantics();
        let outer = tree.node(tree.root().unwrap()).unwrap();
        let pane = tree.node(outer.children[0]).unwrap();
        let header = tree
            .iter()
            .map(|(_, node)| node)
            .find(|node| node.label.as_deref() == Some(label))
            .unwrap();
        assert_eq!(header.bounds, header_rect);
        assert!(!header.state.hidden);
        let parent = tree
            .iter()
            .map(|(_, node)| node)
            .find(|node| node.children.contains(&header.id))
            .expect("the header label has its own tagged parent");
        assert!(parent.is_tagged(use_two_panes));
        assert_eq!(parent.is_tagged(exclude_from_scrolling), pinned);
        assert!(!header.is_tagged(exclude_from_scrolling));
        assert_eq!(parent.tags().len(), if pinned { 2 } else { 1 });
        assert_eq!(outer.children.contains(&parent.id), pinned);
        assert_eq!(pane.children.contains(&parent.id), !pinned);
        assert_eq!(
            tree.iter()
                .filter(|(_, node)| node.is_tagged(exclude_from_scrolling))
                .count(),
            usize::from(pinned)
        );
        assert_eq!(
            pane.state.scroll_metrics.unwrap().offset,
            f64::from(expected_offset)
        );
        let ids = (header.id, parent.id, outer.id, pane.id);
        assert_eq!(*stable_ids.get_or_insert(ids), ids);
    }
}

#[test]
fn pinned_header_moves_out_of_scrolling_semantics_only_after_touch_crosses_boundary() {
    verify(false);
}

#[test]
fn resizing_header_at_its_minimum_tracks_the_same_touch_threshold() {
    verify(true);
}

#[test]
fn paint_only_headers_keep_an_unlabeled_structural_semantics_node() {
    for resizing in [false, true] {
        let controller = ScrollController::new();
        let paint = Widget::box_(Size::new(800., 100.), Color::rgba(0, 0, 255, 255));
        let header: Box<dyn Sliver> = if resizing {
            Box::new(SliverResizingHeader::from_prototypes(
                paint,
                Some(SizedBox::new().height(100.).into()),
                None,
            ))
        } else {
            Box::new(PinnedHeaderSliver::new(paint))
        };
        let content: [Box<dyn Sliver>; 3] = [
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(100.))),
            header,
            Box::new(SliverToBoxAdapter::new(
                SizedBox::new().height(1200.).child(Text::new("Body")),
            )),
        ];
        let mut runtime = Runtime::new(
            Directionality::new(
                TextDirection::Ltr,
                CustomScrollView::new(content).controller(controller.clone()),
            )
            .into(),
        )
        .unwrap();
        let viewport = Constraints::tight(SURFACE);
        let exclude = Viewport::exclude_from_scrolling_tag();
        let panes = Viewport::use_two_pane_semantics_tag();
        for (offset, expected) in [(0., 0), (120., 1)] {
            if offset != 0. {
                assert!(controller.jump_to(offset));
            }
            runtime.run_frame(viewport).unwrap();
            let tree = runtime.tree().semantics();
            let tagged: Vec<_> = tree
                .iter()
                .map(|(_, node)| node)
                .filter(|node| node.is_tagged(exclude))
                .collect();
            assert_eq!(tagged.len(), expected);
            if let Some(node) = tagged.first() {
                assert_eq!(node.tags().len(), 2);
                assert!(node.is_tagged(panes));
                assert!(node.label.is_none());
                assert!(node.children.is_empty());
                assert!(node.actions.is_empty());
            }
        }
    }
}

#[test]
fn a_static_resizing_header_keeps_its_semantic_parent_when_the_scroll_mode_changes() {
    use incular_widgets::SliverHeaderScrollBehavior;

    let controller = ScrollController::new();
    let scene = |behavior| -> Widget {
        let label = Widget::from(Text::new("mode header")).with_key("mode header");
        let header = SliverResizingHeader::new(100., 100., label).scroll_behavior(behavior);
        let children: [Box<dyn Sliver>; 2] = [
            Box::new(header),
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(1200.))),
        ];
        Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new(children).controller(controller.clone()),
        )
        .into()
    };
    let bounds = Constraints::tight(SURFACE);
    let mut runtime = Runtime::new(scene(SliverHeaderScrollBehavior::Pinned)).unwrap();
    runtime.run_frame(bounds).unwrap();
    let root = runtime.tree().root().unwrap();
    let ids = |runtime: &Runtime| {
        let tree = runtime.tree();
        let element = tree.element_with_key(&"mode header".into()).unwrap();
        let semantic = tree.semantic_node_for_element(element).unwrap();
        let parent = tree
            .semantics()
            .iter()
            .find(|(_, node)| node.children.contains(&semantic))
            .unwrap()
            .0;
        (element, semantic, parent)
    };
    let original = ids(&runtime);
    for behavior in [
        SliverHeaderScrollBehavior::Scroll,
        SliverHeaderScrollBehavior::Floating,
        SliverHeaderScrollBehavior::Pinned,
    ] {
        runtime.schedule_update(root, scene(behavior)).unwrap();
        runtime.run_frame(bounds).unwrap();
        assert_eq!(ids(&runtime), original);
    }
}
