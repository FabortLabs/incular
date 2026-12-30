use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{
    InputEvent, Offset, PointerDeviceKind, PointerPhase, Size, PRIMARY_POINTER_BUTTON,
    SECONDARY_POINTER_BUTTON, time::Instant,
};
use incular_platform::{BrowserContextMenu, DomBrowserSelection, DomContextMenuMessenger,
    PlatformEvent, PlatformLifecycle};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_widgets::{
    Center, Directionality, FocusNode, FocusScope, Positioned, SelectableRegion, SelectionAreaController,
    SelectionHandleType, SizedBox, Text, Widget,
};
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::{JsCast, closure::Closure, prelude::*};

mod route_focus;

#[allow(dead_code)]
#[path = "../../../../crates/incular-runtime/tests/flutter350_raw_autocomplete_geometry.rs"]
mod autocomplete_geometry;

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
pub async fn observation() -> String {
    std::panic::set_hook(Box::new(|info| wasm_bindgen::throw_str(&info.to_string())));
    incular_text::register_application_font(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../crates/incular-assets/fonts/Inter-Regular.ttf"
    )));
    outside_tap(true);
    outside_tap(false);
    browser_menu().await;
    browser_menu_owner_handoff();
    browser_touch_taps();
    browser_handle_drag();
    paragraph_device_ratio();
    selectable_lazy_list_jump();
    route_focus::check();
    autocomplete_geometry::verify_scrolled_autocomplete_focus_policy(true);
    "Outside contact, DOM menu, mobile fallback, touch selection, Fuchsia handles, paragraph DPI, default web route focus, and offscreen autocomplete matched".into()
}

fn browser_menu_owner_handoff() {
    let window = web_sys::window().unwrap();
    let document = window.document().unwrap();
    let canvas = document.get_element_by_id("surface").unwrap();
    let a = FocusNode::new();
    let b = FocusNode::new();
    let a_selection = SelectionAreaController::new();
    let b_selection = SelectionAreaController::new();
    let area = |tag: &'static str, text, focus: &FocusNode, selection: &SelectionAreaController| {
        Widget::from(SelectableRegion::new(Widget::from(Text::new(text)).with_key(tag))
            .focus_node(focus.clone())
            .controller(selection.clone()))
        .with_key(incular_widgets::internal::Key::String(format!("region-{tag}")))
    };
    let left = area("left", "Alpha", &a, &a_selection);
    let right = area("right", "Beta", &b, &b_selection);
    let scene = |include_a| -> Widget {
        let mut children = vec![Widget::from(Positioned::new(right.clone())
            .top(0.).left(200.).width(150.).height(40.)).with_key("right-slot")];
        if include_a {
            children.insert(0, Widget::from(Positioned::new(left.clone())
                .top(0.).left(0.).width(150.).height(40.)).with_key("left-slot"));
        }
        Directionality::new(TextDirection::Ltr, incular_widgets::Stack::new(children)).into()
    };
    let mut runtime = Runtime::new(scene(true)).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Linux);
    runtime.set_browser_selection(Box::new(DomBrowserSelection::new(canvas)));
    let _ = runtime.handle_platform_event(PlatformEvent::Lifecycle(PlatformLifecycle::Resumed));
    runtime.run_frame(view_size()).unwrap();
    let click = |runtime: &mut Runtime, tag: &str| {
        let tree = runtime.tree();
        let label = tree.element_with_key(&tag.into()).unwrap();
        let (transform, size) = tree.element_geometry(label).unwrap();
        let layout = tree.text_layout(tree.render_id(label).unwrap()).unwrap();
        let x = layout.line_caret_positions(0).iter().find(|stop| stop.offset == 1).unwrap().x;
        let position = transform.transform_point(Offset::new(x, size.height / 2.));
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
                pointer: 19,
                device: 1,
                kind: PointerDeviceKind::Mouse,
                buttons: if phase == PointerPhase::Down { SECONDARY_POINTER_BUTTON } else { 0 },
                button: Some(SECONDARY_POINTER_BUTTON),
                position,
                phase,
                sample: Default::default(),
            });
        }
        runtime.run_frame(view_size()).unwrap();
    };
    let dom = || window.get_selection().unwrap().unwrap()
        .unchecked_into::<js_sys::Object>().to_string().as_string().unwrap();
    click(&mut runtime, "left");
    assert!(a.has_focus());
    assert_eq!(dom(), "Alpha");
    click(&mut runtime, "right");
    assert!(!a.has_focus());
    assert!(b.has_focus());
    assert_eq!(a_selection.selected_text(), "");
    assert_eq!(dom(), "Beta");
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(false)).unwrap();
    runtime.run_frame(view_size()).unwrap();
    assert!(b.has_focus());
    assert_eq!(b_selection.selected_text(), "Beta");
    assert_eq!(dom(), "Beta", "retiring an old region cannot clear the new owner");
}

async fn browser_menu() {
    let window = web_sys::window().unwrap();
    let document = window.document().unwrap();
    let canvas = document.get_element_by_id("surface").unwrap();
    let mut toggle = BrowserContextMenu::new(DomContextMenuMessenger::new(canvas.clone().into()));
    // Winit uses one prevention flag for pointer, wheel, key and context
    // events. Register its equivalent before the gate installed by the host.
    let prevents_defaults = Rc::new(Cell::new(true));
    let default_handler = Closure::<dyn FnMut(web_sys::Event)>::new({
        let state = Rc::clone(&prevents_defaults);
        move |event: web_sys::Event| {
            if state.get() {
                event.prevent_default();
            }
        }
    });
    canvas.add_event_listener_with_callback("contextmenu", default_handler.as_ref().unchecked_ref())
        .unwrap();
    let permits_native_menu = || {
        let init = web_sys::EventInit::new();
        init.set_bubbles(true);
        init.set_cancelable(true);
        let event = web_sys::Event::new_with_event_init_dict("contextmenu", &init).unwrap();
        let allowed = canvas.dispatch_event(&event).unwrap();
        assert!(prevents_defaults.get(), "input defaults must be restored after the event");
        assert_eq!(allowed, !event.default_prevented());
        allowed
    };
    let selected_dom_text = || {
        window.get_selection().unwrap().unwrap()
            .unchecked_into::<js_sys::Object>().to_string().as_string().unwrap()
    };
    let scene = |controller: &SelectionAreaController, focus: &FocusNode| {
        let label = Widget::from(Text::new("How are you")).with_key("label");
        let region = SelectableRegion::new(Center::new(label))
            .controller(controller.clone())
            .focus_node(focus.clone())
            .context_menu_builder(|_, menu| {
                let copy = menu.button_items.iter().any(|item| {
                    item.button_type() == incular_widgets::ContextMenuButtonType::Copy
                });
                let has_select_all = menu.button_items.iter().any(|item| {
                    item.button_type() == incular_widgets::ContextMenuButtonType::SelectAll
                });
                assert!(copy || has_select_all);
                Widget::from(SizedBox::shrink()).with_key(if copy { "toolbar" } else { "toolbar-no-copy" })
            });
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            FocusScope::new(region).include_semantics(false),
        ))
    };
    let mount = |platform| {
        let controller = SelectionAreaController::new();
        let focus = FocusNode::new();
        let mut runtime = Runtime::new(scene(&controller, &focus)).unwrap();
        runtime.set_text_target_platform(platform);
        let read = Rc::clone(&prevents_defaults);
        let write = Rc::clone(&prevents_defaults);
        let mut browser = DomBrowserSelection::new(canvas.clone());
        browser.gate_host_context_menu(move || read.get(), move |value| write.set(value))
            .unwrap();
        runtime.set_browser_selection(Box::new(browser));
        let _ = runtime.handle_platform_event(PlatformEvent::Lifecycle(PlatformLifecycle::Resumed));
        runtime.run_frame(view_size()).unwrap();
        let tree = runtime.tree();
        let label = tree.element_with_key(&"label".into()).unwrap();
        let region = tree.selectable_text_region(label).unwrap();
        let (transform, size) = tree.element_geometry(label).unwrap();
        let layout = tree.text_layout(tree.render_id(label).unwrap()).unwrap();
        let x = layout.line_caret_positions(0).iter()
            .find(|stop| stop.offset == 6).unwrap().x;
        let point = transform.transform_point(Offset::new(x, size.height / 2.));
        assert_eq!(tree.selectable_text_position_at(label, point), Some(6));
        (runtime, controller, region, point, focus)
    };
    let has_toolbar = |runtime: &Runtime| runtime.tree().element_with_key(&"toolbar".into()).is_some();
    let right_click = |runtime: &mut Runtime, point: Offset| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
                pointer: 1, device: 1, kind: PointerDeviceKind::Mouse,
                buttons: if phase == PointerPhase::Down { SECONDARY_POINTER_BUTTON } else { 0 },
                button: Some(SECONDARY_POINTER_BUTTON),
                position: point, phase, sample: Default::default(),
            });
        }
    };
    let (mut runtime, controller, region, point, focus) = mount(TargetPlatform::Linux);
    let projection_selector = "[data-incular-browser-selection]";
    let stylesheet_count = document.query_selector_all("style").unwrap().length();
    assert_eq!(document.query_selector_all(projection_selector).unwrap().length(), 0);
    focus.request_focus();
    runtime.run_frame(view_size()).unwrap();
    assert!(focus.has_focus());
    assert_eq!(document.query_selector_all(projection_selector).unwrap().length(), 0);
    assert!(!permits_native_menu(), "focus alone is not a projected browser range");
    right_click(&mut runtime, point);
    runtime.run_frame(view_size()).unwrap();
    assert_eq!(controller.selected_text(), "are");
    assert_eq!(selected_dom_text(), "are");
    assert!(permits_native_menu());
    assert!(!has_toolbar(&runtime));
    let projected = document.query_selector(projection_selector).unwrap().unwrap();
    assert_eq!(projected.tag_name(), "SPAN");
    assert_eq!(projected.get_attribute("aria-hidden").as_deref(), Some("true"));
    let style = projected.get_attribute("style").unwrap();
    assert!(style.contains("position:fixed") && style.contains("pointer-events:none"));
    let mouse_down = |button| -> web_sys::Event {
        let init = js_sys::Object::new();
        for (key, value) in [
            ("button", JsValue::from_f64(button)),
            ("clientX", JsValue::from_f64(200.)),
            ("clientY", JsValue::from_f64(300.)),
            ("cancelable", JsValue::TRUE),
        ] {
            assert!(js_sys::Reflect::set(&init, &JsValue::from_str(key), &value).unwrap());
        }
        let constructor = js_sys::Reflect::get(window.as_ref(), &JsValue::from_str("MouseEvent"))
            .unwrap().dyn_into::<js_sys::Function>().unwrap();
        let args = js_sys::Array::of2(&JsValue::from_str("mousedown"), &init);
        js_sys::Reflect::construct(&constructor, &args).unwrap().unchecked_into()
    };
    for button in 0..=4 {
        assert!(projected.dispatch_event(&mouse_down(f64::from(button))).unwrap(),
            "the projection is not a permanent input interceptor");
    }
    assert_eq!(selected_dom_text(), "are");
    right_click(&mut runtime, point);
    runtime.run_frame(view_size()).unwrap();
    assert_eq!(document.query_selector_all(projection_selector).unwrap().length(), 1);
    assert_eq!(document.query_selector_all("style").unwrap().length(), stylesheet_count);

    assert!(focus.has_focus());
    focus.unfocus();
    runtime.run_frame(view_size()).unwrap();
    assert!(!focus.has_focus());
    assert!(!permits_native_menu(), "a delayed contextmenu may not target a blurred region");
    assert_eq!(selected_dom_text(), "", "the blurred region's projection must be gone");
    assert_eq!(controller.selected_text(), "", "active blur clears the retained region selection");
    right_click(&mut runtime, point);
    runtime.run_frame(view_size()).unwrap();
    assert!(focus.has_focus());
    assert_eq!(selected_dom_text(), "are", "a fresh right click may reacquire focus");

    let _ = runtime.handle_platform_event(PlatformEvent::Lifecycle(PlatformLifecycle::Inactive));
    focus.unfocus();
    runtime.run_frame(view_size()).unwrap();
    assert!(!focus.has_focus());
    assert!(!permits_native_menu());
    assert_eq!(selected_dom_text(), "", "inactive blur also detaches the DOM owner");
    assert_eq!(controller.selected_text(), "are", "inactive blur preserves the retained selection");
    let _ = runtime.handle_platform_event(PlatformEvent::Lifecycle(PlatformLifecycle::Resumed));
    right_click(&mut runtime, point);
    runtime.run_frame(view_size()).unwrap();

    toggle.disable_context_menu().await.unwrap();
    focus.unfocus();
    runtime.run_frame(view_size()).unwrap();
    toggle.enable_context_menu().await.unwrap();
    assert!(!permits_native_menu(), "toggle must not resurrect the old owner");
    assert_eq!(selected_dom_text(), "");
    right_click(&mut runtime, point);
    runtime.run_frame(view_size()).unwrap();

    // A live page selection made after the canvas selection belongs to
    // the page. Clearing the Incular region must not erase it.
    let selection = window.get_selection().unwrap().unwrap();
    let page = document.get_element_by_id("page-copy").unwrap();
    let range = document.create_range().unwrap();
    range.select_node_contents(&page).unwrap();
    selection.remove_all_ranges().unwrap();
    selection.add_range(&range).unwrap();
    assert!(!permits_native_menu(), "other page text belongs to its own menu target");
    assert!(runtime.clear_selectable_region_selection(region));
    assert_eq!(selected_dom_text(), "page text");
    assert!(!permits_native_menu());
    selection.remove_all_ranges().unwrap();

    toggle.disable_context_menu().await.unwrap();
    assert!(!permits_native_menu());
    assert!(!has_toolbar(&runtime));
    assert!(runtime.select_all_from_selectable_region_toolbar(region));
    runtime.run_frame(view_size()).unwrap();
    assert_eq!(controller.selected_text(), "How are you");
    assert!(has_toolbar(&runtime));
    assert_eq!(selected_dom_text(), "");
    assert!(runtime.hide_selectable_region_toolbar(region));
    runtime.run_frame(view_size()).unwrap();
    assert!(!has_toolbar(&runtime));

    toggle.enable_context_menu().await.unwrap();
    for platform in [TargetPlatform::Fuchsia, TargetPlatform::MacOs, TargetPlatform::Windows] {
        let (mut other, _, _, point, focus) = mount(platform);
        right_click(&mut other, point);
        other.run_frame(view_size()).unwrap();
        assert!(focus.has_focus());
        assert!(permits_native_menu(), "{platform:?} may use the browser menu");
        focus.unfocus();
        other.run_frame(view_size()).unwrap();
        assert!(!focus.has_focus());
        assert!(!permits_native_menu(), "{platform:?} may not use a stale native menu");
        assert_eq!(selected_dom_text(), "");
    }
    for disabled_before_removal in [false, true] {
        let (mut removed, _, _, point, focus) = mount(TargetPlatform::Linux);
        right_click(&mut removed, point);
        removed.run_frame(view_size()).unwrap();
        assert!(focus.has_focus() && permits_native_menu());
        let retired_projection = document.query_selector(projection_selector).unwrap().unwrap();
        if disabled_before_removal {
            toggle.disable_context_menu().await.unwrap();
            assert!(!permits_native_menu());
        }
        let root = removed.tree().root().unwrap();
        removed.schedule_update(
            root, Directionality::new(TextDirection::Ltr, SizedBox::expand()).into(),
        ).unwrap();
        removed.run_frame(view_size()).unwrap();
        assert!(!retired_projection.is_connected());
        toggle.enable_context_menu().await.unwrap();
        assert!(retired_projection.dispatch_event(&mouse_down(2.)).unwrap());
        assert!(!permits_native_menu(), "an unmounted projection cannot rearm the canvas menu");
        assert_eq!(selected_dom_text(), "");
    }

    let (mut rebuilt, controller, region, point, focus) = mount(TargetPlatform::Linux);
    let root = rebuilt.tree().root().unwrap();
    let old_label = rebuilt.tree().element_with_key(&"label".into()).unwrap();
    for enabled in [false, true, false, true] {
        if enabled {
            toggle.enable_context_menu().await.unwrap();
        } else {
            toggle.disable_context_menu().await.unwrap();
        }
        let _ = rebuilt.hide_selectable_region_toolbar(region);
        let _ = rebuilt.clear_selectable_region_selection(region);
        rebuilt.schedule_update(root, scene(&controller, &focus)).unwrap();
        rebuilt.run_frame(view_size()).unwrap();
        assert_eq!(rebuilt.tree().element_with_key(&"label".into()), Some(old_label));
        right_click(&mut rebuilt, point);
        rebuilt.run_frame(view_size()).unwrap();
        assert_eq!(controller.selected_text(), if enabled { "are" } else { "" });
        assert_eq!(permits_native_menu(), enabled);
        assert!(!has_toolbar(&rebuilt));
        assert_eq!(
            rebuilt.tree().element_with_key(&"toolbar-no-copy".into()).is_some(),
            !enabled,
        );
        assert_eq!(document.query_selector_all("style").unwrap().length(), stylesheet_count);
    }
    drop(rebuilt);
    assert!(document.query_selector(projection_selector).unwrap().is_none());
    for platform in [TargetPlatform::Android, TargetPlatform::Ios] {
        let (mut runtime, controller, _, point, _) = mount(platform);
        pointer(&mut runtime, PointerDeviceKind::Touch, PointerPhase::Down, point);
        runtime.run_frame_at(view_size(), Instant::now() + std::time::Duration::from_millis(501))
            .unwrap();
        pointer(&mut runtime, PointerDeviceKind::Touch, PointerPhase::Up, point);
        runtime.run_frame(view_size()).unwrap();
        assert_eq!(controller.selected_text(), "are");
        assert!(has_toolbar(&runtime), "{platform:?}");
        assert_eq!(selected_dom_text(), "");
        assert!(!permits_native_menu());
    }
    canvas.remove_event_listener_with_callback("contextmenu", default_handler.as_ref().unchecked_ref())
        .unwrap();
}

fn browser_touch_taps() {
    use incular_text::{TextSelection, TextStyle};

    let mount = |platform| {
        let label = Widget::from(Text::new("How are you").style(
            TextStyle::new().font_family("monospace").font_size(48.),
        )).with_key("label");
        let body = Center::new(Widget::selection_area(SelectionAreaController::new(), label));
        let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, body).into()).unwrap();
        runtime.set_text_target_platform(platform);
        runtime.run_frame(view_size()).unwrap();
        let label = runtime.tree().element_with_key(&"label".into()).unwrap();
        (runtime, label)
    };
    let point = |runtime: &Runtime, label, offset| {
        let tree = runtime.tree();
        let (transform, size) = tree.element_geometry(label).unwrap();
        let layout = tree.text_layout(tree.render_id(label).unwrap()).unwrap();
        let x = layout.line_caret_positions(0).iter()
            .find(|stop| stop.offset == offset).unwrap().x;
        let point = transform.transform_point(Offset::new(x, size.height / 2.));
        assert_eq!(tree.selectable_text_position_at(label, point), Some(offset));
        point
    };
    let selected = |runtime: &Runtime, label| runtime.tree().selectable_text_editing_value(label).unwrap().1;
    let touch = |runtime: &mut Runtime, phase, point| {
        pointer(runtime, PointerDeviceKind::Touch, phase, point);
        runtime.run_frame(view_size()).unwrap();
    };

    for platform in [TargetPlatform::Android, TargetPlatform::Fuchsia, TargetPlatform::Ios] {
        let apple = platform == TargetPlatform::Ios;
        let (mut runtime, label) = mount(platform);
        let start = point(&runtime, label, 2);
        touch(&mut runtime, PointerPhase::Down, start);
        touch(&mut runtime, PointerPhase::Up, start);
        assert_eq!(selected(&runtime, label), TextSelection::collapsed(2));
        touch(&mut runtime, PointerPhase::Down, start);
        assert_eq!(
            selected(&runtime, label),
            if apple { TextSelection::collapsed(2) } else { TextSelection::new(0, 3) },
            "{platform:?}",
        );
        let mut end = start;
        for (offset, extent) in [(3, 4), (4, 7), (7, 8), (8, 11), (1, 3)] {
            end = point(&runtime, label, offset);
            touch(&mut runtime, PointerPhase::Move, end);
            assert_eq!(
                selected(&runtime, label),
                TextSelection::new(0, if apple { extent } else { 3 }),
                "{platform:?} at {offset}",
            );
        }
        touch(&mut runtime, PointerPhase::Up, end);
    }
    let (mut runtime, label) = mount(TargetPlatform::Ios);
    let start = point(&runtime, label, 2);
    for phase in [PointerPhase::Down, PointerPhase::Up, PointerPhase::Down, PointerPhase::Up] {
        touch(&mut runtime, phase, start);
    }
    assert_eq!(selected(&runtime, label), TextSelection::collapsed(2));
}

fn browser_handle_drag() {
    use incular_text::{TextSelection, TextStyle};
    use std::time::Duration;

    let canvas = web_sys::window().unwrap().document().unwrap()
        .get_element_by_id("surface").unwrap();
    let label = Widget::from(Text::new("Hello world, how are you today?")
        .style(TextStyle::new().font_size(24.))).with_key("handle-text");
    let widget = SelectableRegion::new(Center::new(label))
        .context_menu_builder(|_, _| Widget::from(SizedBox::shrink()).with_key("handle-toolbar"))
        .selection_handle_builder(|_, handle| {
            let name = match handle.handle_type {
                SelectionHandleType::Left => "handle-start",
                SelectionHandleType::Right => "handle-end",
                SelectionHandleType::Collapsed => "handle-collapsed",
            };
            let rect = handle.rect();
            Widget::from(Positioned::new(SizedBox::from_size(rect.size))
                .left(rect.origin.x).top(rect.origin.y)).with_key(name)
        });
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, widget).into()).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Fuchsia);
    runtime.set_browser_selection(Box::new(DomBrowserSelection::new(canvas)));
    let mut time = Instant::now();
    runtime.run_frame_at(view_size(), time).unwrap();
    let label = runtime.tree().element_with_key(&"handle-text".into()).unwrap();
    let at = |runtime: &Runtime, offset| {
        let tree = runtime.tree();
        let (transform, _) = tree.element_geometry(label).unwrap();
        let layout = tree.text_layout(tree.render_id(label).unwrap()).unwrap();
        let x = layout.line_caret_positions(0).iter()
            .find(|stop| stop.offset == offset).unwrap().x;
        let line = &layout.lines[0];
        transform.transform_point(Offset::new(x + 1., line.top + line.height - 2.))
    };
    let visible = |runtime: &Runtime, key: &str| runtime.tree().element_with_key(&key.into()).is_some();
    let check = |runtime: &Runtime, begin, end| {
        let tree = runtime.tree();
        assert_eq!(tree.retained_paragraph_selections(label), [TextSelection::new(begin, end)]);
        assert!(visible(runtime, "handle-start") && visible(runtime, "handle-end"));
        assert!(!visible(runtime, "handle-toolbar"));
    };
    let first = at(&runtime, 7);
    pointer(&mut runtime, PointerDeviceKind::Touch, PointerPhase::Down, first);
    time += Duration::from_millis(600);
    runtime.run_frame_at(view_size(), time).unwrap();
    pointer(&mut runtime, PointerDeviceKind::Touch, PointerPhase::Up, first);
    time += Duration::from_millis(500);
    runtime.run_frame_at(view_size(), time).unwrap();
    check(&runtime, 6, 11);

    for (start, target, expected) in [(true, 1, (1, 11)), (false, 20, (1, 20))] {
        let handles = runtime.tree().selectable_region_handles_state(label).unwrap().handles().unwrap();
        let origin = if start { handles.start.anchor } else { handles.end.unwrap().anchor };
        let destination = at(&runtime, target);
        pointer(&mut runtime, PointerDeviceKind::Touch, PointerPhase::Down, origin);
        pointer(&mut runtime, PointerDeviceKind::Touch, PointerPhase::Move, destination);
        time += Duration::from_millis(150);
        runtime.run_frame_at(view_size(), time).unwrap();
        assert!(!visible(&runtime, "handle-toolbar"));
        pointer(&mut runtime, PointerDeviceKind::Touch, PointerPhase::Up, destination);
        time += Duration::from_millis(150);
        runtime.run_frame_at(view_size(), time).unwrap();
        check(&runtime, expected.0, expected.1);
    }
}

fn paragraph_device_ratio() {
    use incular_text::{RichText, TextSpan};
    use incular_widgets::{RichParagraph, internal::WidgetTree};
    use std::sync::Arc;

    let scene = |ratio: Option<f64>| {
        let paragraph = RichParagraph::new(RichText::new(TextSpan::new("Hello")))
            .text_direction(TextDirection::Ltr);
        let paragraph = if let Some(ratio) = ratio {
            paragraph.device_pixel_ratio(ratio)
        } else {
            paragraph
        };
        Widget::from(paragraph).with_key("dpr-paragraph")
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(None)).unwrap();
    tree.layout(view_size()).unwrap();
    let _ = tree.paint();
    let label = tree.element_with_key(&"dpr-paragraph".into()).unwrap();
    let render = tree.render_id(label).unwrap();
    let clusters = tree.text_layout(render).unwrap().lines[0].clusters.clone();
    assert_eq!(tree.paragraph_device_pixel_ratio(label), Some(1.));
    assert_eq!(tree.render_needs_paint(render), Some(false));

    tree.update(root, scene(Some(2.))).unwrap();
    assert_eq!(tree.paragraph_device_pixel_ratio(label), Some(2.));
    assert_eq!(tree.render_needs_layout(render), Some(false));
    assert_eq!(tree.render_needs_paint(render), Some(true));
    assert!(Arc::ptr_eq(&clusters, &tree.text_layout(render).unwrap().lines[0].clusters));
    let _ = tree.paint();
    tree.update(root, scene(Some(2.))).unwrap();
    assert_eq!(tree.render_needs_paint(render), Some(false));
}

fn selectable_lazy_list_jump() {
    use incular_widgets::{ListView, ScrollController, internal::Key};

    let canvas = web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .get_element_by_id("surface")
        .unwrap();
    for platform in [
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let controller = ScrollController::new();
        let list = ListView::builder(200, |index| {
            let label = Widget::from(Text::new(format!("Item {index}\nLine 2\nLine 3")))
                .with_key(Key::String(format!("selectable-row-{index}")));
            Widget::from(SelectableRegion::new(label))
        })
        .controller(controller.clone());
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, list).into()).unwrap();
        runtime.set_text_target_platform(platform);
        runtime.set_browser_selection(Box::new(DomBrowserSelection::new(canvas.clone())));
        let first = Key::String("selectable-row-0".to_owned());
        runtime.run_frame(view_size()).unwrap();
        assert!(
            runtime.tree().element_with_key(&first).is_some(),
            "{platform:?}"
        );
        assert!(controller.jump_to(5000.), "{platform:?}");
        runtime.run_frame(view_size()).unwrap();
        assert_eq!(controller.offset(), 5000., "{platform:?}");
        assert!(
            runtime.tree().element_with_key(&first).is_none(),
            "{platform:?}"
        );
        assert!(
            (1..200).any(|index| {
                let tree = runtime.tree();
                let key = Key::String(format!("selectable-row-{index}"));
                tree.element_with_key(&key)
                    .and_then(|element| tree.element_bounds(element))
                    .is_some_and(|bounds| bounds.origin.y >= 0. && bounds.origin.y < 600.)
            }),
            "jump must materialize a newly visible text row: {platform:?}"
        );
    }
}
