//! Mounted title metadata follows Flutter 3.50's combined update contract.

use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_platform::ApplicationSwitcherDescription;
use incular_widgets::{
    Center, Placeholder, SizedBox, Title, TitleController, TitleData, TitleError, Widget,
    WidgetsApp, WindowChromeSink,
    internal::{Key, WidgetTree},
};

const GREEN: Color = Color::rgba(0, 255, 0, 255);
const UPDATED_GREEN: Color = Color::rgba(0, 255, 2, 255);

#[derive(Default)]
struct Chrome(RefCell<Vec<ApplicationSwitcherDescription>>);

impl WindowChromeSink for Chrome {
    fn set_title(&self, _title: &str) -> bool {
        panic!("combined sink should get one atomic title/color message");
    }

    fn set_application_switcher_description(&self, data: &TitleData, _: Option<&TitleData>) {
        self.0
            .borrow_mut()
            .push(data.application_switcher_description());
    }
}

fn expected(label: &str, color: u32) -> ApplicationSwitcherDescription {
    ApplicationSwitcherDescription {
        label: Some(label.to_owned()),
        primary_color: Some(color),
    }
}

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .unwrap();
}

fn title(label: &str, color: Color, sink: Rc<Chrome>) -> Widget {
    Title::new(label, color, Placeholder::new())
        .with_sink(sink)
        .into()
}

#[test]
fn title_has_safe_diagnostics_an_empty_default_and_an_opaque_color_requirement() {
    let title = Title::new("Awesome app", GREEN, SizedBox::shrink());
    assert!(format!("{title:?}").contains("Awesome app"));
    let empty = Title::untitled(GREEN, SizedBox::shrink());
    assert!(format!("{empty:?}").contains("Title"));
    assert_eq!(empty.data().title, "");
    assert_eq!(empty.data().color, GREEN);
    assert_eq!(
        Title::try_new("", Color::rgba(0, 0, 0, 0), SizedBox::shrink()).err(),
        Some(TitleError::TransparentColor)
    );
    assert!(
        std::panic::catch_unwind(|| {
            Title::untitled(Color::rgba(0, 0, 0, 0), SizedBox::shrink())
        })
        .is_err()
    );
}

#[test]
fn the_initial_combined_update_has_an_empty_string_and_no_descriptor_side_effect() {
    let sink = Rc::new(Chrome::default());
    let unused = Title::new("unmounted", Color::BLACK, SizedBox::shrink())
        .with_sink(sink.clone())
        .into_widget();
    drop(unused);
    let widget = Title::untitled(GREEN, SizedBox::shrink())
        .with_sink(sink.clone())
        .into_widget();
    assert!(sink.0.borrow().is_empty());

    let mut tree = WidgetTree::new();
    let root = tree.mount(widget.clone()).unwrap();
    layout(&mut tree);
    assert_eq!(*sink.0.borrow(), [expected("", 4_278_255_360)]);
    tree.update(root, widget).unwrap();
    layout(&mut tree);
    tree.update(root, title("", GREEN, sink.clone())).unwrap();
    layout(&mut tree);
    assert_eq!(*sink.0.borrow(), [expected("", 4_278_255_360)]);
}

#[test]
fn equal_rebuilds_are_silent_and_title_or_color_changes_send_both_fields_once() {
    let sink = Rc::new(Chrome::default());
    let mut tree = WidgetTree::new();
    let owner = tree.mount(title("title", GREEN, sink.clone())).unwrap();
    layout(&mut tree);
    for (label, color) in [
        ("title", GREEN),
        ("title2", UPDATED_GREEN),
        ("title2", UPDATED_GREEN),
        ("title2", GREEN),
        ("title3", GREEN),
    ] {
        tree.update(owner, title(label, color, sink.clone()))
            .unwrap();
        layout(&mut tree);
    }
    assert_eq!(
        *sink.0.borrow(),
        [
            expected("title", 4_278_255_360),
            expected("title2", 4_278_255_362),
            expected("title2", 4_278_255_360),
            expected("title3", 4_278_255_360),
        ]
    );

    let replacement = Rc::new(Chrome::default());
    tree.update(owner, title("title3", GREEN, replacement.clone()))
        .unwrap();
    layout(&mut tree);
    assert_eq!(*replacement.0.borrow(), [expected("title3", 4_278_255_360)]);
    assert_eq!(sink.0.borrow().len(), 4);
}

#[test]
fn live_controller_updates_the_mounted_title_after_the_next_layout() {
    let sink = Rc::new(Chrome::default());
    let controller = TitleController::new("old", GREEN);
    let widget = Title::untitled(GREEN, Placeholder::new())
        .with_controller(controller.clone())
        .with_sink(sink.clone())
        .into_widget();
    let mut tree = WidgetTree::new();
    tree.mount(widget).unwrap();
    layout(&mut tree);
    assert_eq!(controller.set("new", UPDATED_GREEN), Ok(true));
    assert_eq!(sink.0.borrow().len(), 1);
    layout(&mut tree);
    assert_eq!(
        *sink.0.borrow(),
        [
            expected("old", 4_278_255_360),
            expected("new", 4_278_255_362)
        ]
    );
}

#[test]
fn a_title_can_occupy_zero_area_and_still_publish_the_switcher_value() {
    let sink = Rc::new(Chrome::default());
    let title_key = Key::Value(350_610);
    let title = title("", Color::WHITE, sink.clone()).with_key(title_key.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Center::new(SizedBox::shrink().child(title)).into())
        .unwrap();
    layout(&mut tree);
    let node = tree.element_with_key(&title_key).unwrap();
    assert_eq!(tree.element_bounds(node).unwrap().size, Size::new(0., 0.));
    assert_eq!(*sink.0.borrow(), [expected("", u32::MAX)]);
}

#[test]
fn widgets_app_does_not_send_native_title_metadata_until_mounted() {
    let sink = Rc::new(Chrome::default());
    let widget = WidgetsApp::empty()
        .title("Awesome app")
        .color(GREEN)
        .title_sink(sink.clone())
        .into_widget();
    assert!(sink.0.borrow().is_empty());
    let mut tree = WidgetTree::new();
    tree.mount(widget).unwrap();
    layout(&mut tree);
    assert_eq!(*sink.0.borrow(), [expected("Awesome app", 4_278_255_360)]);
}

#[test]
fn mounted_title_metadata_encodes_the_flutter_platform_channel_payload() {
    use incular_platform::{
        FlutterPlatformMessenger, SystemChrome,
        message_codecs::{JsonMethodCodec, MethodCall},
    };
    use std::{
        convert::Infallible,
        future::{Future, ready},
        pin::pin,
        task::{Context, Poll, Waker},
    };

    type Log = Rc<RefCell<Vec<(&'static str, MethodCall<serde_json::Value>)>>>;
    struct Transport(Log);
    impl FlutterPlatformMessenger for Transport {
        type Error = Infallible;

        fn send_platform_message(
            &mut self,
            channel: &'static str,
            payload: Option<Vec<u8>>,
        ) -> impl Future<Output = Result<Option<Vec<u8>>, Self::Error>> {
            let call = JsonMethodCodec::decode_method_call(&payload.unwrap()).unwrap();
            self.0.borrow_mut().push((channel, call));
            ready(Ok(Some(b"[null]".to_vec())))
        }
    }

    struct Bridge(RefCell<SystemChrome<Transport>>);
    impl WindowChromeSink for Bridge {
        fn set_title(&self, _: &str) -> bool {
            panic!("expected the combined operation")
        }

        fn set_application_switcher_description(&self, data: &TitleData, _: Option<&TitleData>) {
            let mut chrome = self.0.borrow_mut();
            let call = chrome
                .set_application_switcher_description(data.application_switcher_description());
            assert!(matches!(
                pin!(call).poll(&mut Context::from_waker(Waker::noop())),
                Poll::Ready(Ok(())),
            ));
        }
    }

    let log = Log::default();
    let sink = Rc::new(Bridge(RefCell::new(SystemChrome::new(Transport(
        log.clone(),
    )))));
    let widget = Title::untitled(GREEN, SizedBox::shrink())
        .with_sink(sink)
        .into_widget();
    let mut tree = WidgetTree::new();
    let owner = tree.mount(widget.clone()).unwrap();
    layout(&mut tree);
    tree.update(owner, widget).unwrap();
    layout(&mut tree);
    assert_eq!(
        *log.borrow(),
        [(
            "flutter/platform",
            MethodCall {
                method: "SystemChrome.setApplicationSwitcherDescription".into(),
                arguments: serde_json::json!({"label": "", "primaryColor": 4_278_255_360_u32}),
            }
        )]
    );
}
