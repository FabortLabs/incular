use incular_config::{Constraints, TextDirection};
use incular_core::{
    InputEvent, Offset, PointerDeviceKind, PointerPhase, Size, PRIMARY_POINTER_BUTTON,
    time::Instant,
};
use incular_platform::{PlatformEvent, PlatformLifecycle};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_widgets::{
    Center, Directionality, SelectionAreaController, Text, Widget,
};
use wasm_bindgen::prelude::*;

fn view_size() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn pointer(runtime: &mut Runtime, kind: PointerDeviceKind, phase: PointerPhase, position: Offset) {
    let _ = runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 1,
            kind,
            buttons: if phase == PointerPhase::Up { 0 } else { PRIMARY_POINTER_BUTTON },
            button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
            position,
            phase,
            sample: Default::default(),
        },
        Instant::now(),
    );
}

fn outside_tap(active: bool) {
    let controller = SelectionAreaController::new();
    let label = Widget::from(Text::new("Hello world")).with_key("label");
    let view = Directionality::new(
        TextDirection::Ltr,
        Center::new(Widget::selection_area(controller.clone(), label)),
    );
    let mut runtime = Runtime::new(view.into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    let _ = runtime.handle_platform_event(PlatformEvent::Lifecycle(PlatformLifecycle::Resumed));
    runtime.run_frame(view_size()).unwrap();
    let tree = runtime.tree();
    let label = tree.element_with_key(&"label".into()).unwrap();
    let bounds = tree.element_bounds(label).unwrap();
    let center_y = bounds.size.height / 2.;
    let first = bounds.origin + Offset::new(1., center_y);
    let last = bounds.origin + Offset::new(bounds.size.width - 1., center_y);
    let outside = bounds.origin - Offset::new(10., 10.);
    for (phase, point) in [
        (PointerPhase::Down, first),
        (PointerPhase::Move, last),
        (PointerPhase::Up, last),
    ] {
        pointer(&mut runtime, PointerDeviceKind::Mouse, phase, point);
    }
    runtime.run_frame(view_size()).unwrap();
    assert_eq!(controller.selected_text(), "Hello world");
    if !active {
        let _ = runtime.handle_platform_event(PlatformEvent::Lifecycle(PlatformLifecycle::Inactive));
    }
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        pointer(&mut runtime, PointerDeviceKind::Touch, phase, outside);
    }
    runtime.run_frame(view_size()).unwrap();
    assert_eq!(controller.selected_content().is_none(), active);
    assert_eq!(runtime.tree().retained_paragraph_selections(label).is_empty(), active);
}

#[wasm_bindgen]
pub fn observation() -> String {
    std::panic::set_hook(Box::new(|info| wasm_bindgen::throw_str(&info.to_string())));
    incular_text::register_application_font(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../crates/incular-web/fonts/Inter-Regular.ttf"
    )));
    outside_tap(true);
    outside_tap(false);
    "Mounted selection clears on a resumed outside tap and survives inactivation".into()
}
