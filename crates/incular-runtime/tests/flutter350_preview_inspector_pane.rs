use incular_config::Constraints;
use incular_controls::widget_previews::{PreviewLayout, PreviewSearchControls, PreviewToolbar};
use incular_core::{InputEvent, Offset, PointerPhase, Size, ValueNotifier};
use incular_runtime::Runtime;
use incular_widgets::{
    Directionality, Focus, FocusNode, SizedBox, TextDirection, Widget,
    widget_previews::search::PreviewSearch,
};

fn layout(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(1012., 600.)))
        .unwrap();
}

fn click_inspector(runtime: &mut Runtime) {
    let nodes: Vec<_> = runtime
        .tree()
        .semantics()
        .iter()
        .filter_map(|(_, node)| {
            (node.label.as_deref() == Some("Widget Inspector") && node.bounds.size.height > 0.)
                .then_some(node.bounds)
        })
        .collect();
    assert!(!nodes.is_empty(), "inspector switch must remain mounted");
    let rect = nodes[0];
    let position = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
    for phase in [PointerPhase::Move, PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
        layout(runtime);
    }
}

#[test]
fn toolbar_toggles_the_real_inspector_pane_without_replacing_the_preview() {
    let visible = ValueNotifier::new(false);
    let toolbar = PreviewToolbar::new(
        PreviewSearchControls::new(PreviewSearch::default()),
        ValueNotifier::new(PreviewLayout::Grid),
        visible.clone(),
        || {},
    );
    let focus = FocusNode::new();
    let body = toolbar.with_inspector_pane(
        Widget::from(
            Focus::new(SizedBox::new().width(2000.).height(100.))
                .node(focus.clone())
                .autofocus(true),
        )
        .with_key("live-preview"),
        Widget::from(SizedBox::new().width(2000.).height(100.)).with_key("actual-inspector"),
    );
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, body).into()).unwrap();
    layout(&mut runtime);
    let tree = runtime.tree();

    let content = "live-preview".into();
    let inspector = "actual-inspector".into();
    let before = tree.element_with_key(&content).unwrap();
    assert!(!visible.value());
    assert!(tree.element_with_key(&inspector).is_none());
    assert!(focus.has_primary_focus());
    assert_eq!(tree.element_bounds(before).unwrap().size.width, 1012.);

    click_inspector(&mut runtime);
    let tree = runtime.tree();
    assert!(visible.value());
    let mounted = tree.element_with_key(&inspector).unwrap();
    assert_eq!(tree.element_with_key(&content), Some(before));
    assert!(focus.has_primary_focus());
    let left = tree.element_bounds(before).unwrap();
    let right = tree.element_bounds(mounted).unwrap();
    assert!((left.size.width - 700.).abs() < 0.001, "{left:?}");
    assert!((right.origin.x - 712.).abs() < 0.001, "{right:?}");
    assert!((right.size.width - 300.).abs() < 0.001, "{right:?}");
    assert_eq!(right.origin.y, 0.);
    assert_eq!(right.size.height, 600.);

    for (phase, x) in [
        (PointerPhase::Down, 706.),
        (PointerPhase::Move, 806.),
        (PointerPhase::Up, 806.),
    ] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(x, 300.),
        });
        layout(&mut runtime);
    }
    let moved = runtime.tree().element_bounds(mounted).unwrap();
    let shift = 100. * 1000. / 1012.;
    assert!((moved.origin.x - 712. - shift).abs() < 0.001, "{moved:?}");
    assert!((moved.size.width - 300. + shift).abs() < 0.001, "{moved:?}");

    click_inspector(&mut runtime);
    let tree = runtime.tree();
    assert!(!visible.value());
    assert!(!tree.element_exists(mounted));
    assert!(tree.element_with_key(&inspector).is_none());
    assert_eq!(tree.element_with_key(&content), Some(before));
    assert!(focus.has_primary_focus());
    assert_eq!(tree.element_bounds(before).unwrap().size.width, 1012.);

    click_inspector(&mut runtime);
    let tree = runtime.tree();
    let reopened = tree.element_with_key(&inspector).unwrap();
    assert_ne!(reopened, mounted);
    assert!((tree.element_bounds(reopened).unwrap().origin.x - 712.).abs() < 0.001);
    assert_eq!(tree.element_with_key(&content), Some(before));
}
