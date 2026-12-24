use std::time::{Duration, Instant};

use incular_config::{AxisDirection, Constraints, TextDirection};
use incular_core::{Color, Offset, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_rendering::PaintCommand;
use incular_widgets::{
    Center, Directionality, GlowingOverscrollIndicator, ListView, SizedBox,
    StretchingOverscrollIndicator, Widget,
    internal::{ElementId, RenderKind, WidgetTree},
};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};

fn scene(widget: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, widget).into()
}

#[test]
fn empty_stretch_indicator_mounts_and_does_not_paint_an_effect() {
    let mut tree = WidgetTree::new();
    tree.mount(scene(StretchingOverscrollIndicator::empty(
        AxisDirection::Down,
    )))
    .unwrap();
    tree.layout(Constraints::tight(WINDOW)).unwrap();
    assert!(
        !tree
            .paint()
            .expanded()
            .commands()
            .iter()
            .any(|op| matches!(op, PaintCommand::FillPath { .. }))
    );
}

#[test]
fn both_indicators_preserve_a_tight_zero_area() {
    let glow = Color::rgba(0x11, 0x22, 0x33, 0xff);
    for indicator in [
        Widget::from(GlowingOverscrollIndicator::empty(AxisDirection::Down, glow)),
        Widget::from(StretchingOverscrollIndicator::new(
            AxisDirection::Down,
            ListView::new(Vec::<Widget>::new()),
        )),
    ] {
        let mut tree = WidgetTree::new();
        tree.mount(scene(Center::new(
            SizedBox::shrink().child(indicator.with_key("zero indicator")),
        )))
        .unwrap();
        tree.layout(Constraints::tight(WINDOW)).unwrap();
        let indicator = tree.element_with_key(&"zero indicator".into()).unwrap();
        assert_eq!(tree.element_bounds(indicator).unwrap().size, Size::ZERO);
        let _ = tree.paint();
    }
}

fn viewport(tree: &WidgetTree, id: ElementId) -> Option<ElementId> {
    if matches!(
        tree.render_id(id).and_then(|r| tree.render_object_kind(r)),
        Some(RenderKind::SliverViewport { .. })
    ) {
        return Some(id);
    }
    tree.children(id)?
        .iter()
        .find_map(|&child| viewport(tree, child))
}

#[test]
fn removing_the_indicator_mid_spring_drops_the_old_viewport_and_ticker() {
    let mut tree = WidgetTree::new();
    let rows = (0..20).map(|_| {
        SizedBox::new()
            .height(100.)
            .child(Widget::box_(Size::new(800., 100.), Color::WHITE))
    });
    let root = tree
        .mount(scene(StretchingOverscrollIndicator::new(
            AxisDirection::Down,
            ListView::new(rows.map(Widget::from).collect::<Vec<_>>()),
        )))
        .unwrap();
    let constraints = Constraints::tight(WINDOW);
    tree.layout(constraints).unwrap();
    let viewport = viewport(&tree, root).unwrap();
    let start = Instant::now();
    let mut send = |phase, y, millis| {
        tree.dispatch_gesture(PointerEvent {
            pointer: 1,
            phase,
            position: Offset::new(200., y),
            time: start + Duration::from_millis(millis),
        });
    };
    send(PointerPhase::Down, 200., 0);
    send(PointerPhase::Move, 350., 150);
    send(PointerPhase::Move, 500., 300);
    send(PointerPhase::Up, 500., 301);
    for time in [301, 401] {
        tree.update_compositor(start + Duration::from_millis(time))
            .unwrap();
        tree.layout(constraints).unwrap();
    }
    assert!(
        tree.element_bounds(viewport).unwrap().size.height > WINDOW.height,
        "the spring is still stretching before disposal"
    );

    tree.update(root, scene(SizedBox::new())).unwrap();
    tree.layout(constraints).unwrap();
    assert!(tree.element_bounds(viewport).is_none());
    for time in (402..1600).step_by(16) {
        tree.update_compositor(start + Duration::from_millis(time))
            .unwrap();
        tree.layout(constraints).unwrap();
        let _ = tree.paint();
    }
}

#[test]
fn stretch_effect_retains_the_same_child_through_rest_and_both_edges() {
    use incular_config::Axis;
    use incular_widgets::StretchEffect;
    let content = Widget::from(SizedBox::square(100.)).with_key("stretch content");
    let build = |strength| {
        scene(Center::new(StretchEffect::new(
            strength,
            Axis::Vertical,
            content.clone(),
        )))
    };
    let mut tree = WidgetTree::new();
    let constraints = Constraints::tight(WINDOW);
    let root = tree.mount(build(0.)).unwrap();
    tree.layout(constraints).unwrap();
    let child = tree.element_with_key(&"stretch content".into()).unwrap();
    for strength in [0.5_f32, 0.25, -0.5, 0.] {
        tree.update(root, build(strength)).unwrap();
        tree.layout(constraints).unwrap();
        assert_eq!(
            tree.element_with_key(&"stretch content".into()),
            Some(child)
        );
        assert_eq!(
            tree.element_bounds(child).unwrap().size.height,
            100. * (1. + strength.abs()),
        );
    }
}
