use incular_config::{Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{Center, RawTooltip, RawTooltipController, Text, WidgetsApp};
use std::time::Duration;

fn scene(annotated: bool) -> (Runtime, RawTooltipController, Instant) {
    let controller = RawTooltipController::new();
    let tooltip = RawTooltip::with_animated_builder(Text::new("Bar"), |_| Text::new("Foo").into())
        .controller(controller.clone());
    let tooltip = if annotated {
        tooltip.semantics_tooltip("Foo")
    } else {
        tooltip.clear_semantics_tooltip()
    };
    let mut runtime = Runtime::new(WidgetsApp::new(Center::new(tooltip)).into()).unwrap();
    let now = Instant::now();
    frame(&mut runtime, now);
    (runtime, controller, now)
}

fn frame(runtime: &mut Runtime, at: Instant) {
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), at)
        .unwrap();
}

#[test]
fn the_closed_tooltip_annotation_is_on_the_anchor_label_node_not_its_own_node() {
    let (runtime, _, _) = scene(true);
    let semantics = runtime.tree().semantics();
    let bar: Vec<_> = semantics
        .iter()
        .filter_map(|(_, node)| (node.label.as_deref() == Some("Bar")).then_some(node))
        .collect();
    assert_eq!(bar.len(), 1, "{}", runtime.tree().semantics_debug_dump());
    assert_eq!(bar[0].state.tooltip.as_deref(), Some("Foo"));
    assert_eq!(bar[0].state.text_direction, Some(TextDirection::Ltr));
    assert_eq!(
        semantics
            .iter()
            .filter(|(_, node)| node.state.tooltip.as_deref() == Some("Foo"))
            .count(),
        1
    );
    assert!(
        !semantics
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("Foo"))
    );
}

#[test]
fn excluding_the_tooltip_does_not_erase_label_direction_or_the_visual_builder() {
    let (mut runtime, controller, now) = scene(false);
    let semantics = runtime.tree().semantics();
    let bar = semantics
        .iter()
        .find_map(|(_, node)| (node.label.as_deref() == Some("Bar")).then_some(node))
        .unwrap();
    assert_eq!(bar.state.text_direction, Some(TextDirection::Ltr));
    assert!(
        semantics
            .iter()
            .all(|(_, node)| node.state.tooltip.is_none())
    );
    assert!(
        !semantics
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("Foo"))
    );

    assert!(controller.ensure_visible_at(now + Duration::from_millis(10)));
    frame(&mut runtime, now + Duration::from_millis(10));
    frame(&mut runtime, now + Duration::from_millis(162));
    assert!(
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("Foo"))
    );
}

fn explicitly_overlay(child: impl Into<incular_widgets::Widget>) -> incular_widgets::Widget {
    use incular_navigation::{Overlay, OverlayEntry};
    use incular_widgets::Directionality;
    let overlay = Overlay::new();
    overlay.insert(OverlayEntry::new(child));
    Directionality::new(TextDirection::Ltr, overlay.host()).into()
}

#[test]
fn semantics_tooltip_on_an_empty_anchor_remains_during_the_first_fade_frame() {
    use incular_widgets::{FadeTransition, Positioned, SizedBox, Stack, Widget};

    let controller = RawTooltipController::new();
    let tooltip =
        RawTooltip::with_animated_builder(SizedBox::new().width(10.).height(10.), |opacity| {
            FadeTransition::from_animation(opacity, Text::new("TIP"))
        })
        .controller(controller.clone())
        .semantics_tooltip("TIP");
    let anchored = Positioned::builder()
        .left(780.)
        .top(300.)
        .child(tooltip)
        .build();
    let mut runtime =
        Runtime::new(explicitly_overlay(Stack::new([Widget::from(anchored)]))).unwrap();
    let now = Instant::now();
    frame(&mut runtime, now);

    let semantics = runtime.tree().semantics();
    let closed = semantics
        .iter()
        .find_map(|(id, node)| (node.state.tooltip.as_deref() == Some("TIP")).then_some((id, node)))
        .expect("empty anchor still exposes the tooltip annotation");
    assert_eq!(closed.1.state.text_direction, Some(TextDirection::Ltr));
    assert!(closed.1.children.is_empty());
    let id = closed.0;
    assert!(controller.ensure_visible_at(now));
    frame(&mut runtime, now + Duration::from_secs(2));

    let semantics = runtime.tree().semantics();
    let fading_in = semantics.node(id).expect("annotation retains its identity");
    assert_eq!(fading_in.state.tooltip.as_deref(), Some("TIP"));
    assert_eq!(
        fading_in.children.len(),
        1,
        "{}",
        runtime.tree().semantics_debug_dump()
    );
    let shell = semantics.node(fading_in.children[0]).unwrap();
    assert!(
        shell.label.is_none(),
        "transparent tooltip text is not yet announced as a label"
    );
}

#[test]
fn visible_overlay_text_does_not_merge_into_the_anchor_or_break_list_order() {
    use incular_semantics::{SemanticNodeId, SemanticsTree};
    use incular_widgets::{FadeTransition, ListView, Widget};

    fn labels(tree: &SemanticsTree, ids: &[SemanticNodeId], out: &mut Vec<String>) {
        for &id in ids {
            let node = tree.node(id).unwrap();
            if let Some(label) = &node.label {
                out.push(label.clone());
            }
            labels(tree, &node.children, out);
        }
    }

    let controller = RawTooltipController::new();
    let tooltip = RawTooltip::with_animated_builder(Text::new("child"), |opacity| {
        FadeTransition::from_animation(opacity, Text::new("B"))
    })
    .touch_delay(Duration::from_secs(50))
    .controller(controller.clone())
    .semantics_tooltip("B");
    let rows: [Widget; 3] = [
        Text::new("before").into(),
        tooltip.into(),
        Text::new("after").into(),
    ];
    let mut runtime = Runtime::new(explicitly_overlay(ListView::new(rows))).unwrap();
    let now = Instant::now();
    frame(&mut runtime, now);
    assert!(controller.ensure_visible_at(now + Duration::from_millis(10)));
    frame(&mut runtime, now + Duration::from_millis(10));
    frame(&mut runtime, now + Duration::from_secs(2));

    let semantics = runtime.tree().semantics();
    let anchor = semantics
        .iter()
        .find_map(|(_, node)| (node.label.as_deref() == Some("child")).then_some(node))
        .expect("anchor label remains its own node");
    assert_eq!(anchor.state.tooltip.as_deref(), Some("B"));
    let mut descendants = Vec::new();
    labels(semantics, &anchor.children, &mut descendants);
    assert_eq!(
        descendants,
        ["B"],
        "{}",
        runtime.tree().semantics_debug_dump()
    );
    let mut traversal = Vec::new();
    labels(semantics, semantics.roots(), &mut traversal);
    assert_eq!(traversal, ["before", "child", "B", "after"]);
}
