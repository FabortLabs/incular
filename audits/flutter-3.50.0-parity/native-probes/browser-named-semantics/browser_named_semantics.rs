use std::{cell::Cell, rc::Rc};

use incular_accessibility::{MobileAccessibilityProjection, SemanticAction};
use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_desktop::DesktopSemanticsEvent;
use incular_runtime::Runtime;
use incular_widgets::{Column, Directionality, Semantics, SizedBox, Widget};
use wasm_bindgen::prelude::*;
use web_sys::{Element, EventTarget, HtmlCanvasElement, KeyboardEvent};
use winit::window::WindowId;

// Compile the real DOM publisher. These three shims are unrelated to
// tree publication: waking Winit and relaying live keyboard input.
#[path = "../../../../crates/incular-web/src/semantics.rs"]
mod semantics;
fn wake_host() {}
mod page_events {
    use super::*;
    pub fn forward_traversal_key(_: &KeyboardEvent, _: &HtmlCanvasElement) -> bool {
        false
    }
}
mod text_input {
    use super::*;
    pub fn dispatch_key_copy(_: &KeyboardEvent, _: &HtmlCanvasElement) {}
    pub fn is_editor(_: &EventTarget) -> bool {
        false
    }
}

fn scene(order: &[u64], named_owner: Option<&str>, taps: Option<&Rc<Cell<usize>>>) -> Widget {
    let mut owner = Semantics::new(SizedBox::square(10.)).container(taps.is_some());
    if let Some(name) = named_owner {
        owner = owner.traversal_parent_identifier(name);
    } else {
        owner = owner.container(true);
    }
    if taps.is_some() {
        owner = owner.label("Owner");
    }
    let body = std::iter::once(Widget::from(owner).with_key(100_u64))
        .chain(order.iter().map(|&i| {
            let item = Semantics::new(SizedBox::square(10.)).container(taps.is_some());
            let item = if let Some(name) = named_owner {
                item.traversal_child_identifier(name)
            } else {
                item.container(true)
            };
            let item = if let Some(taps) = taps {
                let taps = Rc::clone(taps);
                item.label(format!("Child {i}"))
                    .on_tap(move || taps.set(taps.get() + 1))
            } else {
                item
            };
            Widget::from(item).with_key(i)
        }))
        .chain([SizedBox::square(10.).into()]);
    Directionality::new(TextDirection::Ltr, Column::new(body)).into()
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn same_parent(left: &Element, right: &Element) {
    assert!(
        left.parent_node()
            .unwrap()
            .is_same_node(right.parent_node().as_ref())
    );
}

fn all_nodes(document: &web_sys::Document) -> Vec<Element> {
    let nodes = document
        .query_selector_all("[data-incular-semantics]")
        .unwrap();
    (0..nodes.length())
        .map(|i| nodes.item(i).unwrap().dyn_into::<Element>().unwrap())
        .filter(|element| {
            element
                .get_attribute("data-incular-semantics")
                .and_then(|value| value.parse::<u64>().ok())
                .is_some()
        })
        .collect()
}

#[wasm_bindgen]
pub fn observation() -> String {
    std::panic::set_hook(Box::new(|info| {
        let _ = web_sys::window()
            .unwrap()
            .document()
            .unwrap()
            .document_element()
            .unwrap()
            .set_attribute("data-probe-panic", &info.to_string());
    }));
    // The original web branch uses the unlabelled scenes. They stay as
    // two or three ordered roots, independently of the named relation.
    for count in 1..=2 {
        let order = (1..=count as u64).collect::<Vec<_>>();
        let mut runtime = Runtime::new(scene(&order, Some("111"), None)).unwrap();
        frame(&mut runtime);
        let tree = runtime.tree();
        let graph = tree.semantics();
        assert_eq!(graph.roots().len(), count + 1);
        assert_eq!(tree.semantic_inverse_hit_test_roots(), graph.roots());
        assert_eq!(graph.iter().count(), count + 1);
        for (i, id) in graph.roots().iter().enumerate() {
            let node = graph.node(*id).unwrap();
            assert!(node.children.is_empty() && node.label.is_none());
            assert_eq!(
                node.bounds,
                Rect::from_origin_size(Offset::new(395., i as f32 * 10.), Size::new(10., 10.),)
            );
        }
    }

    // Actual DOM adapter with two named labels. Reversing physical order
    // with the same IDs changes aria-owns order; changing the name keeps
    // the owning relation, and removing it clears the stale attribute.
    let document = web_sys::window().unwrap().document().unwrap();
    let canvas: HtmlCanvasElement = document
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    document.body().unwrap().append_child(&canvas).unwrap();
    let window = WindowId::dummy();
    semantics::register(window, canvas);
    let enable: web_sys::HtmlElement = document
        .query_selector("[data-incular-semantics=placeholder]")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    enable.click();
    assert_eq!(
        semantics::take_events(),
        [(window, DesktopSemanticsEvent::Enable)]
    );
    let taps = Rc::new(Cell::new(0));
    let mut projection = MobileAccessibilityProjection::new();
    let mut runtime = Runtime::new(scene(&[1, 2], Some("111"), Some(&taps))).unwrap();
    let host_root = runtime.tree().root().unwrap();
    let mut original = None;
    let mut original_child_ids = std::collections::HashMap::new();
    for (order, owner) in [
        (&[1, 2][..], Some("111")),
        (&[2, 1][..], Some("111")),
        (&[2, 1][..], Some("renamed")),
        (&[2][..], Some("renamed")),
        (&[2][..], None),
    ] {
        runtime
            .schedule_update(host_root, scene(order, owner, Some(&taps)))
            .unwrap();
        frame(&mut runtime);
        let graph = runtime.tree().semantics();
        let update = projection.sync(graph).unwrap();
        semantics::publish(window, update);
        let nodes = all_nodes(&document);
        assert_eq!(nodes.len(), order.len() + 1);
        let first = &nodes[0];
        assert_eq!(first.get_attribute("aria-label").as_deref(), Some("Owner"));
        let parent_id = first.id();
        assert!(!parent_id.is_empty());
        assert_eq!(
            original.get_or_insert(parent_id.clone()),
            &parent_id,
            "owner {owner:?}, order {order:?}"
        );
        let mut ids = Vec::new();
        for (&index, child) in order.iter().zip(&nodes[1..]) {
            assert_eq!(
                child.get_attribute("aria-label").unwrap(),
                format!("Child {index}")
            );
            assert_ne!(child.id(), parent_id);
            same_parent(first, child);
            let id = child.id();
            assert_eq!(
                original_child_ids
                    .entry(index)
                    .or_insert_with(|| id.clone()),
                &id
            );
            ids.push(id);
            let native_id = child
                .get_attribute("data-incular-semantics")
                .unwrap()
                .parse()
                .unwrap();
            child.dyn_ref::<web_sys::HtmlElement>().unwrap().click();
            let events = semantics::take_events();
            assert_eq!(
                events,
                [(
                    window,
                    DesktopSemanticsEvent::Action {
                        native_id,
                        action: SemanticAction::Activate,
                    }
                )]
            );
            let action = projection
                .translate_action(native_id, SemanticAction::Activate)
                .unwrap();
            let before = taps.get();
            assert!(runtime.dispatch_semantic_action(action.node, action.action));
            assert_eq!(taps.get(), before + 1);
        }
        assert_eq!(
            first.get_attribute("aria-owns"),
            owner.map(|_| ids.join(" ")),
        );
    }
    semantics::unregister(window);
    assert!(all_nodes(&document).is_empty());

    measured_portal_ownership(&document, window);
    "Web traversal preserves DOM ancestry and publishes ordered ARIA ownership, including measured portals".into()
}

fn measured_portal_ownership(document: &web_sys::Document, window: WindowId) {
    use incular_navigation::Overlay;
    use incular_widgets::{
        Align, Alignment, OverlayPortal, OverlayPortalController, Positioned, Stack,
        TransientPresentation,
    };

    let canvas: HtmlCanvasElement = document
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    document.body().unwrap().append_child(&canvas).unwrap();
    semantics::register(window, canvas);
    assert_eq!(
        semantics::take_events(),
        [(window, DesktopSemanticsEvent::Enable)]
    );

    let controller = OverlayPortalController::new();
    controller.show();
    let portal = OverlayPortal::new(Semantics::new(SizedBox::square(20.)).label("Portal anchor"))
        .controller(controller.clone())
        .presentation(TransientPresentation::Overlay)
        .overlay_child_layout_builder(|_, _| {
            Stack::new([Widget::from(
                Positioned::new(
                    Semantics::new(SizedBox::from_size(Size::new(24., 12.))).label("Portal popup"),
                )
                .left(200.)
                .top(40.),
            )])
            .into()
        });
    let mut runtime =
        Runtime::new(Overlay::wrap(Align::new(Alignment::BOTTOM_LEFT, portal))).unwrap();
    let mut projection = MobileAccessibilityProjection::new();
    let find = |label| {
        document
            .query_selector(&format!(r#"[aria-label="{label}"]"#))
            .unwrap()
    };
    let publish = |runtime: &mut Runtime, projection: &mut MobileAccessibilityProjection| {
        frame(runtime);
        semantics::publish(window, projection.sync(runtime.tree().semantics()).unwrap());
    };

    publish(&mut runtime, &mut projection);
    let anchor = find("Portal anchor").unwrap();
    let popup = find("Portal popup").unwrap();
    same_parent(&anchor, &popup);
    assert_eq!(anchor.get_attribute("aria-owns"), Some(popup.id()));
    let popup_bounds = runtime
        .tree()
        .semantics()
        .iter()
        .find_map(|(_, node)| {
            (node.label.as_deref() == Some("Portal popup")).then_some(node.bounds)
        })
        .unwrap();
    assert_eq!(
        popup_bounds,
        Rect::from_origin_size(Offset::new(200., 40.), Size::new(24., 12.))
    );

    controller.hide();
    publish(&mut runtime, &mut projection);
    let anchor = find("Portal anchor").unwrap();
    assert!(find("Portal popup").is_none());
    assert_eq!(anchor.get_attribute("aria-owns"), None);

    semantics::unregister(window);
    assert!(all_nodes(document).is_empty());
}
