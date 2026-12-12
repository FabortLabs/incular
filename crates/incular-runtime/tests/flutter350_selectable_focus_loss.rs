use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_platform::{PlatformEvent, PlatformLifecycle};
use incular_runtime::Runtime;
use incular_widgets::{
    Column, Directionality, Focus, FocusNode, SelectableRegion, SelectionAreaController, SizedBox,
    Text, Widget,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn examine(lose: PlatformLifecycle, expected: &str, focus_descendant_first: bool) {
    let focus = FocusNode::new();
    let descendant = FocusNode::new();
    let outside = FocusNode::new();
    let controller = SelectionAreaController::new();
    let label = Widget::from(Text::new("How are you")).with_key("label");
    let inside: [Widget; 2] = [
        label,
        Focus::new(SizedBox::new().width(50.).height(30.))
            .node(descendant.clone())
            .into(),
    ];
    let region = SelectableRegion::new(Column::new(inside))
        .focus_node(focus.clone())
        .controller(controller.clone());
    let children: [Widget; 2] = [
        region.into(),
        Focus::new(SizedBox::new().width(50.).height(30.))
            .node(outside.clone())
            .into(),
    ];
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, Column::new(children)).into())
            .unwrap();
    let _ = runtime.handle_platform_event(PlatformEvent::Lifecycle(PlatformLifecycle::Resumed));
    frame(&mut runtime);
    focus.request_focus();
    frame(&mut runtime);
    assert!(focus.has_primary_focus());
    let label = runtime.tree().element_with_key(&"label".into()).unwrap();
    let area = runtime.tree().selectable_text_region(label).unwrap();
    assert!(runtime.select_all_from_selectable_region_toolbar(area));
    frame(&mut runtime);
    assert_eq!(controller.selected_text(), "How are you");
    if focus_descendant_first {
        descendant.request_focus();
        frame(&mut runtime);
        assert!(descendant.has_primary_focus());
        assert!(focus.has_focus());
        assert_eq!(controller.selected_text(), "How are you");
    }
    let _ = runtime.handle_platform_event(PlatformEvent::Lifecycle(lose));
    outside.request_focus();
    frame(&mut runtime);
    assert!(outside.has_primary_focus());
    assert!(!focus.has_focus());
    assert_eq!(controller.selected_text(), expected);
}

#[test]
fn moving_focus_out_of_a_running_selection_region_deselects_the_text() {
    examine(PlatformLifecycle::Resumed, "", false);
    examine(PlatformLifecycle::Resumed, "", true);
}

#[test]
fn moving_focus_out_of_an_inactive_region_keeps_its_retained_selection() {
    examine(PlatformLifecycle::Inactive, "How are you", true);
}
