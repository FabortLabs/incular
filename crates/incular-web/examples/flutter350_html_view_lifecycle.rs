//! Browser fixture for the public tag-based HtmlElementView API.
#[cfg(target_arch = "wasm32")]
mod browser {
    use std::cell::{Cell, RefCell};

    use incular_core::{Color, Offset, Rect, Size};
    use incular_runtime::{Application, Signal};
    use incular_web::{HtmlElementView, register_view_factory};
    use incular_widgets::{
        Align, Alignment, Center, Clip, ClipRect, ClipShape, ColoredBox, Column, CustomClipper,
        GestureDetector, GlobalKey, PlatformViewHitTestBehavior, Semantics, SizedBox, Widget,
    };
    use serde_json::{Value, json};
    use wasm_bindgen::prelude::*;

    thread_local! {
        static MODE: Signal<u8> = Signal::new(0);
        static CREATED: Cell<u32> = const { Cell::new(0) };
        static CONNECTED_AT_CREATION: Cell<bool> = const { Cell::new(false) };
        static TAPS: Cell<u32> = const { Cell::new(0) };
        static LAST_CREATED: RefCell<Option<web_sys::HtmlElement>> = const { RefCell::new(None) };
    }

    fn watch(view: HtmlElementView) -> HtmlElementView {
        view.on_element_created(|element| {
            if element.is_connected() {
                CONNECTED_AT_CREATION.set(true);
            }
            element
                .set_attribute("data-fixture-created", &element.tag_name())
                .unwrap();
            LAST_CREATED.set(Some(element));
        })
        .on_platform_view_created(|_| CREATED.with(|count| count.set(count.get() + 1)))
    }

    fn view(tag: &str) -> HtmlElementView {
        watch(HtmlElementView::from_tag_name(tag))
    }

    fn registered(name: &str) -> HtmlElementView {
        watch(HtmlElementView::new(name))
    }

    fn register_fixtures() {
        use wasm_bindgen::JsCast as _;

        let doc = web_sys::window().unwrap().document().unwrap();
        for (name, tag) in [("webview", "div"), ("maps", "section")] {
            let doc = doc.clone();
            assert!(register_view_factory(name, move |id, params| {
                let node = doc
                    .create_element(tag)?
                    .dyn_into::<web_sys::HtmlElement>()
                    .map_err(JsValue::from)?;
                node.set_attribute("data-fixture-factory", name)?;
                if name == "webview" {
                    node.set_attribute("role", "region")?;
                    node.set_attribute("aria-label", "Registered native view")?;
                }
                node.set_attribute("data-fixture-factory-id", &id.0.to_string())?;
                let params = params.map_or_else(|| "absent".into(), Value::to_string);
                node.set_attribute("data-fixture-params", &params)?;
                Ok(node)
            }));
        }
        assert!(!register_view_factory("webview", |_, _| panic!(
            "duplicate replaced factory"
        )));
        let shared = doc
            .create_element("div")
            .unwrap()
            .dyn_into::<web_sys::HtmlElement>()
            .unwrap();
        shared
            .set_attribute("data-fixture-factory", "shared")
            .unwrap();
        assert!(register_view_factory("shared", move |_, _| Ok(
            shared.clone()
        )));
    }

    struct InsetClip(f32);

    impl CustomClipper for InsetClip {
        fn get_clip(&self, size: Size) -> ClipShape {
            ClipShape::Rect(Rect::from_origin_size(
                Offset::new(self.0, 10.),
                Size::new(size.width / 2., size.height - 20.),
            ))
        }
    }

    #[wasm_bindgen]
    pub fn start_html_view_fixture() {
        register_fixtures();
        let retained_key = GlobalKey::new();
        let app = Application::new(move |_| {
            let mode = MODE.with(Signal::get);
            if (14..=16).contains(&mode) {
                let sized = SizedBox::new()
                    .width(200.)
                    .height(100.)
                    .child(Widget::from(registered("webview")).with_key(retained_key));
                if mode == 14 {
                    return Center::new(sized).into();
                }
                let aligned = Align::new(Alignment::BOTTOM_RIGHT, sized);
                return if mode == 16 {
                    Semantics::new(aligned).container(true).into()
                } else {
                    aligned.into()
                };
            }
            if (20..=22).contains(&mode) {
                let native = view("div").on_element_created(|element| {
                    element
                        .style()
                        .set_property("background", "rgb(15, 60, 220)")
                        .unwrap();
                });
                let clip = ClipRect::new(native)
                    .custom_clipper(InsetClip(if mode == 20 { 20. } else { 60. }))
                    .clip_behavior(if mode == 22 {
                        Clip::None
                    } else {
                        Clip::HardEdge
                    });
                let slot = SizedBox::new().width(200.).height(120.).child(clip);
                return Center::new(ColoredBox::new(Color::rgba(0, 255, 0, 255), slot)).into();
            }
            let (node, width, height): (Option<Widget>, _, _) = match mode {
                0 => (Some(view("div").into()), 200., 100.),
                1 => (Some(view("div").into()), 100., 50.),
                3 => (Some(view("script").is_visible(false).into()), 200., 100.),
                4 => (
                    Some(
                        view("table")
                            .hit_test_behavior(PlatformViewHitTestBehavior::Transparent)
                            .into(),
                    ),
                    200.,
                    100.,
                ),
                6 => (Some(registered("webview").into()), 200., 100.),
                7 => (Some(registered("webview").into()), 100., 50.),
                8 => (Some(registered("maps").into()), 200., 100.),
                9 => (
                    Some(
                        Column::new([json!("foobar"), json!(123)].into_iter().map(|params| {
                            SizedBox::new()
                                .width(200.)
                                .height(100.)
                                .child(registered("webview").creation_params(params))
                        }))
                        .into(),
                    ),
                    200.,
                    200.,
                ),
                11 => (
                    Some(
                        Column::new((0..2).map(|_| {
                            SizedBox::new()
                                .width(200.)
                                .height(100.)
                                .child(registered("shared"))
                        }))
                        .into(),
                    ),
                    200.,
                    200.,
                ),
                13 => (Some(registered("shared").into()), 200., 100.),
                17 => (Some(view("div").into()), 0., 0.),
                18 => (Some(view("div").into()), 100., 100.),
                _ => (None, 100., 50.),
            };
            let mut sized = SizedBox::new().width(width).height(height);
            if let Some(node) = node {
                sized = sized.child(node);
            }
            Center::new(
                GestureDetector::new(ColoredBox::new(Color::rgba(0, 255, 0, 255), sized))
                    .on_tap(|| TAPS.with(|count| count.set(count.get() + 1))),
            )
            .into()
        })
        .unwrap();
        let embedded = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("embedded-canvas"))
            .is_some();
        if embedded {
            incular_web::run_application_in(
                app,
                incular_web::CanvasTarget::Element("embedded-canvas".into()),
            )
            .unwrap();
        } else {
            incular_web::run_application(app).unwrap();
        }
    }

    #[wasm_bindgen]
    pub fn set_html_view_mode(mode: u8) {
        MODE.with(|current| current.set(mode));
    }

    #[wasm_bindgen]
    pub fn creation_callbacks() -> u32 {
        CREATED.with(Cell::get)
    }

    #[wasm_bindgen]
    pub fn last_created_element() -> JsValue {
        LAST_CREATED.with(|slot| {
            slot.borrow()
                .as_ref()
                .map_or(JsValue::NULL, |node| node.clone().into())
        })
    }

    #[wasm_bindgen]
    pub fn tap_count() -> u32 {
        TAPS.with(Cell::get)
    }

    #[wasm_bindgen]
    pub fn connected_at_creation() -> bool {
        CONNECTED_AT_CREATION.with(Cell::get)
    }
}

fn main() {}
