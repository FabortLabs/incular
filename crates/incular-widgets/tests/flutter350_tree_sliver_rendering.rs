//! Pinned tree-sliver geometry and paint-window cases.

use std::{cell::RefCell, rc::Rc};

use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Canvas, DisplayList};
use incular_widgets::{
    CustomPaint, CustomPainter, CustomScrollView, ScrollController, Semantics, SizedBox, Sliver,
    TreeSliver, TreeSliverNode, Widget,
    internal::{Key, WidgetTree},
};

fn roots() -> Vec<TreeSliverNode<&'static str>> {
    let leaf = TreeSliverNode::new;
    vec![
        leaf("First"),
        leaf("Second").with_children([
            leaf("alpha").with_children([leaf("uno"), leaf("dos"), leaf("tres")]),
            leaf("beta"),
            leaf("kappa"),
        ]),
        leaf("Third")
            .with_children([leaf("gamma"), leaf("delta"), leaf("epsilon")])
            .expanded(true),
        leaf("Fourth"),
    ]
}

struct RecordPaint(&'static str, Rc<RefCell<Vec<&'static str>>>);

impl CustomPainter for RecordPaint {
    fn paint(&self, size: Size) -> DisplayList {
        self.1.borrow_mut().push(self.0);
        let mut canvas = Canvas::default();
        canvas.rect(Rect::from_origin_size(Offset::ZERO, size), Color::WHITE);
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self.0 != old.0
    }
}

fn check_cache_paint(use_builder: bool) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sliver = TreeSliver::new(roots(), {
        let log = log.clone();
        move |node, _| {
            Widget::from(CustomPaint::from_painter(
                Size::new(300., 200.),
                RecordPaint(node.content(), log.clone()),
            ))
            .with_key(*node.content())
        }
    });
    let sliver = if use_builder {
        sliver.row_extent_builder(|_| 200.)
    } else {
        sliver.row_extent(200.)
    };
    let scroll = ScrollController::new();
    let view = CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>])
        .controller(scroll.clone())
        .clip_behavior(if use_builder {
            Clip::HardEdge
        } else {
            Clip::None
        });
    let mut tree = WidgetTree::new();
    tree.mount(view.into()).unwrap();
    let host = Constraints::tight(Size::new(800., 600.));
    tree.layout(host).unwrap();
    assert_eq!((scroll.offset(), scroll.max_offset()), (0., 800.));

    let gamma = tree
        .element_with_key(&Key::from("gamma"))
        .expect("gamma is cached");
    let gamma_render = tree.render_id(gamma).unwrap();
    let _ = tree.paint();
    assert_eq!(*log.borrow(), ["First", "Second", "Third"]);
    assert_eq!(tree.render_needs_paint(gamma_render), Some(true));

    log.borrow_mut().clear();
    scroll.jump_to(200.);
    tree.layout(host).unwrap();
    let _ = tree.paint();
    assert_eq!(scroll.offset(), 200.);
    assert_eq!(*log.borrow(), ["gamma"]);
    assert_eq!(tree.element_with_key(&Key::from("gamma")), Some(gamma));
    assert_eq!(tree.render_needs_paint(gamma_render), Some(false));
}

#[test]
fn fixed_extent_cache_materializes_tree_rows_without_painting_them() {
    check_cache_paint(false);
}

#[test]
fn an_extent_builder_caches_rows_without_painting_them() {
    check_cache_paint(true);
}

#[test]
fn tree_rows_can_be_smaller_than_the_default_without_leaving_gaps() {
    let tree_sliver = TreeSliver::new(roots(), |node, _| {
        Widget::from(SizedBox::new()).with_key(*node.content())
    })
    .row_extent(20.);
    let view = CustomScrollView::new([Box::new(tree_sliver) as Box<dyn Sliver>]);
    let mut tree = WidgetTree::new();
    tree.mount(view.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(400., 400.)))
        .unwrap();
    for (index, name) in [
        "First", "Second", "Third", "gamma", "delta", "epsilon", "Fourth",
    ]
    .into_iter()
    .enumerate()
    {
        let element = tree.element_with_key(&Key::from(name)).unwrap();
        let bounds = tree.element_bounds(element).unwrap();
        assert_eq!(
            (bounds.origin.y, bounds.size.height),
            (20. * index as f32, 20.),
            "{name}"
        );
    }
}

#[test]
fn extent_builder_values_smaller_than_the_estimate_are_authoritative() {
    let sliver = TreeSliver::new(roots(), |node, _| {
        Widget::from(SizedBox::new()).with_key(*node.content())
    })
    .row_extent_builder(|node| {
        if *node.content() == "Second" {
            30.
        } else {
            10.
        }
    });
    let view = CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]);
    let mut tree = WidgetTree::new();
    tree.mount(view.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(400., 400.)))
        .unwrap();
    for (name, y, height) in [
        ("First", 0., 10.),
        ("Second", 10., 30.),
        ("Third", 40., 10.),
        ("gamma", 50., 10.),
        ("delta", 60., 10.),
        ("epsilon", 70., 10.),
        ("Fourth", 80., 10.),
    ] {
        let element = tree.element_with_key(&Key::from(name)).unwrap();
        let bounds = tree.element_bounds(element).unwrap();
        assert_eq!((bounds.origin.y, bounds.size.height), (y, height), "{name}");
    }
}

#[test]
fn cached_rows_keep_accessibility_geometry_without_a_paint_layer() {
    let sliver = TreeSliver::new(roots(), |node, _| {
        Widget::from(
            Semantics::new(SizedBox::new())
                .container(true)
                .label(*node.content()),
        )
        .with_key(*node.content())
    })
    .row_extent(200.);
    let view = CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]);
    let mut tree = WidgetTree::new();
    let owner = tree.mount(view.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let gamma = tree.element_with_key(&Key::from("gamma")).unwrap();
    let direct_row = |name| {
        let mut row = tree.element_with_key(&Key::from(name)).unwrap();
        while let Some(parent) = tree.parent(row) {
            if parent == owner {
                return tree.render_id(row).unwrap();
            }
            row = parent;
        }
        panic!("row must be a viewport descendant")
    };
    let viewport = tree.render_id(owner).unwrap();
    assert!(tree.paints_child(viewport, direct_row("First")));
    assert!(!tree.paints_child(viewport, direct_row("gamma")));
    tree.update_semantics();
    let id = tree
        .semantic_node_for_element(gamma)
        .expect("cached semantic row");
    let node = tree.semantics().node(id).unwrap();
    assert_eq!(node.label.as_deref(), Some("gamma"));
    assert_eq!(
        (node.bounds.origin.y, node.bounds.size.height),
        (600., 200.)
    );
}

#[cfg(debug_assertions)]
#[test]
fn tree_sliver_only_accepts_a_downward_viewport_in_debug() {
    use incular_config::Axis;
    use incular_widgets::{Directionality, TextDirection};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    for (axis, reverse, direction) in [
        (Axis::Vertical, true, "up"),
        (Axis::Horizontal, true, "left"),
        (Axis::Horizontal, false, "right"),
    ] {
        let rows = TreeSliver::new(roots(), |_, _| SizedBox::new());
        let view = CustomScrollView::new([Box::new(rows) as Box<dyn Sliver>])
            .scroll_direction(axis)
            .reverse(reverse);
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, view).into())
            .unwrap();
        let error = catch_unwind(AssertUnwindSafe(|| {
            tree.layout(Constraints::tight(Size::new(800., 600.)))
                .unwrap()
        }))
        .expect_err("not a downward viewport");
        let message = error
            .downcast_ref::<String>()
            .expect("debug assertion message");
        assert!(
            message
                .contains("TreeSliver is only supported in Viewports with an AxisDirection.down.")
        );
        assert!(message.ends_with(&format!("AxisDirection.{direction}.")));
    }
}

#[test]
fn expanding_a_segment_keeps_signed_row_positions_and_a_shared_clip() {
    use incular_rendering::PaintCommand;
    use std::time::{Duration, Instant};

    let log = Rc::new(RefCell::new(Vec::new()));
    let sliver = TreeSliver::new(roots(), {
        let log = log.clone();
        move |node, _| {
            Widget::from(CustomPaint::from_painter(
                Size::new(300., 40.),
                RecordPaint(node.content(), log.clone()),
            ))
            .with_key(*node.content())
        }
    });
    let tree_controller = sliver.controller();
    let second = tree_controller.get_node_for(&"Second").unwrap();
    let view =
        CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]).clip_behavior(Clip::None);
    let mut tree = WidgetTree::new();
    tree.mount(view.into()).unwrap();
    let host = Constraints::tight(Size::new(800., 600.));
    let now = Instant::now();
    let frame = |tree: &mut WidgetTree, milliseconds| {
        tree.tick_animations(now + Duration::from_millis(milliseconds));
        tree.layout(host).unwrap();
        tree.update_compositor(now + Duration::from_millis(milliseconds))
            .unwrap();
        tree.paint()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushClip { rect } => Some(*rect),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(frame(&mut tree, 0).is_empty());
    assert!(tree_controller.expand_node_at(second, now));
    let column = |tree: &WidgetTree| {
        ["alpha", "beta", "kappa", "Third"].map(|name| {
            let row = tree.element_with_key(&Key::from(name)).unwrap();
            tree.element_bounds(row).unwrap().origin.y
        })
    };

    let initial_clip = frame(&mut tree, 0);
    assert_eq!(column(&tree), [-40., 0., 40., 80.]);
    assert_eq!(
        initial_clip,
        [Rect::from_origin_size(
            Offset::new(0., 80.),
            Size::new(800., 200.)
        )]
    );

    let partial_clip = frame(&mut tree, 50);
    let snap = column(&tree).map(|value| value.round());
    assert_eq!(snap, [0., 40., 80., 120.]);
    assert_eq!(partial_clip.len(), 1);
    assert_eq!(partial_clip[0].origin, Offset::new(0., 80.));
    assert!((partial_clip[0].size.height - 240.).abs() < 0.001);

    let settled = frame(&mut tree, 160);
    assert_eq!(column(&tree), [80., 120., 160., 200.]);
    assert!(
        settled.is_empty(),
        "stale clips after settling: {settled:?}"
    );
}

#[test]
fn overlapping_tree_animations_keep_separate_clip_rectangles() {
    use incular_rendering::PaintCommand;
    use std::time::{Duration, Instant};

    let sliver = TreeSliver::new(roots(), |_, _| {
        Widget::box_(Size::new(300., 40.), Color::WHITE)
    });
    let controller = sliver.controller();
    let second = controller.get_node_for(&"Second").unwrap();
    let third = controller.get_node_for(&"Third").unwrap();
    let view =
        CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]).clip_behavior(Clip::None);
    let mut tree = WidgetTree::new();
    tree.mount(view.into()).unwrap();
    let host = Constraints::tight(Size::new(800., 600.));
    let now = Instant::now();
    let clips = |tree: &mut WidgetTree, ms| {
        let stamp = now + Duration::from_millis(ms);
        tree.tick_animations(stamp);
        tree.layout(host).unwrap();
        tree.update_compositor(stamp).unwrap();
        tree.paint()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushClip { rect } => Some((
                    rect.origin.x.round(),
                    rect.origin.y.round(),
                    rect.size.width.round(),
                    (rect.origin.y + rect.size.height).round(),
                )),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(clips(&mut tree, 0).is_empty());
    assert!(controller.expand_node_at(second, now));
    assert!(controller.collapse_node_at(third, now));
    assert_eq!(
        clips(&mut tree, 0),
        [(0., 80., 800., 120.), (0., 120., 800., 280.),]
    );
    assert_eq!(
        clips(&mut tree, 50),
        [(0., 80., 800., 160.), (0., 160., 800., 280.),]
    );
    assert!(clips(&mut tree, 160).is_empty());
}
