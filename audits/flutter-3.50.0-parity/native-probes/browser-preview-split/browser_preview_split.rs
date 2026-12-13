use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, PRIMARY_POINTER_BUTTON, PointerPhase, Size, time::Instant};
use incular_widgets::{
    Directionality, SizedBox, Widget,
    internal::{PointerDeviceKind, RawPointerEvent, SplitView, WidgetTree},
    widget_previews::preview_split_view,
};
use wasm_bindgen::{JsCast, prelude::*};
use web_sys::{Document, HtmlElement};

fn frame_style(document: &Document, id: &str) -> HtmlElement {
    document.get_element_by_id(id).unwrap().dyn_into().unwrap()
}

fn pointer(tree: &mut WidgetTree, id: u64, phase: PointerPhase, position: Offset) {
    let (buttons, changed_button) = match phase {
        PointerPhase::Down => (PRIMARY_POINTER_BUTTON, Some(PRIMARY_POINTER_BUTTON)),
        PointerPhase::Up => (0, Some(PRIMARY_POINTER_BUTTON)),
        PointerPhase::Cancel => (0, None),
        _ => (PRIMARY_POINTER_BUTTON, None),
    };
    let event = RawPointerEvent::new(
        0,
        id,
        PointerDeviceKind::Mouse,
        buttons,
        position,
        phase,
        Instant::now(),
    )
    .with_button(changed_button);
    let hit = tree.pointer_hit_test(position);
    let _ = tree.dispatch_raw_pointer_with_hit(1, event, &hit);
    let _ = tree.dispatch_pointer_gesture_raw_with_hit(1, event, &hit);
    tree.settle_uncontested_raw_arena(1, event);
}

#[wasm_bindgen]
pub fn observation() -> String {
    std::panic::set_hook(Box::new(|info| wasm_bindgen::throw_str(&info.to_string())));
    let doc = web_sys::window().unwrap().document().unwrap();
    let frame = frame_style(&doc, "frame");
    let styled = frame_style(&doc, "styled");
    let original = || {
        assert_eq!(
            frame.style().get_property_value("pointer-events").unwrap(),
            ""
        );
        assert_eq!(
            styled.style().get_property_value("pointer-events").unwrap(),
            "auto"
        );
        assert_eq!(
            styled.style().get_property_priority("pointer-events"),
            "important"
        );
        assert_eq!(doc.element_from_point(20., 20.).unwrap().id(), "frame");
    };
    let suspended = |phase| {
        for frame in [&frame, &styled] {
            assert_eq!(
                frame.style().get_property_value("pointer-events").unwrap(),
                "none",
                "did not suspend pointer events at {phase}",
            );
        }
        assert_eq!(doc.element_from_point(20., 20.).unwrap().id(), "surface");
    };
    let tree_config: Widget = Directionality::new(
        TextDirection::Ltr,
        preview_split_view(
            SplitView::horizontal(
                Widget::from(SizedBox::expand()).with_key("first"),
                SizedBox::expand(),
            )
            .split_fraction(0.7),
        ),
    )
    .into();
    let c = Constraints::tight(Size::new(1000., 600.));
    let mut tree = WidgetTree::new();
    tree.mount(tree_config.clone()).unwrap();
    tree.layout(c).unwrap();
    let _ = tree.paint();
    let first = tree.element_with_key(&"first".into()).unwrap();
    let first = tree.element_bounds(first).unwrap();
    let go = Offset::new(first.origin.x + first.size.width + 6., 300.);

    original();
    pointer(&mut tree, 1, PointerPhase::Down, go);
    suspended("pressed");
    pointer(&mut tree, 1, PointerPhase::Up, go);
    original();

    pointer(&mut tree, 2, PointerPhase::Down, go);
    suspended("pressed before cancel");
    pointer(&mut tree, 2, PointerPhase::Cancel, go);
    original();

    pointer(&mut tree, 3, PointerPhase::Down, go);
    suspended("pressed before unmount");
    tree.mount(SizedBox::shrink().into()).unwrap();
    tree.layout(c).unwrap();
    original();

    "iframe hit testing suspended on pointer down and restored on up, cancel and unmount".into()
}
