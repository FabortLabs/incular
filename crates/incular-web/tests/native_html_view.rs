#![cfg(not(target_arch = "wasm32"))]

use std::{cell::RefCell, rc::Rc};

use incular_core::{FlutterError, Size};
use incular_runtime::Runtime;
use incular_web::HtmlElementView;
use incular_widgets::{Center, SizedBox, Stack, Widget};

#[test]
fn html_view_constructs_but_reports_an_unsupported_host_only_when_mounted() {
    let errors = Rc::new(RefCell::new(Vec::new()));
    let created = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let errors = errors.clone();
            move |details| {
                errors
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned());
            }
        },
        || {
            let html = HtmlElementView::new("webview").on_platform_view_created({
                let created = created.clone();
                move |id| created.borrow_mut().push(id)
            });
            let html = Widget::from(html).with_key("browser view");
            assert!(errors.borrow().is_empty());
            let scene = |child| {
                Center::new(SizedBox::new().width(100.).height(100.).child(Stack::new([
                    Widget::from(SizedBox::new().width(100.).height(100.)).with_key("sibling"),
                    child,
                ])))
                .into()
            };
            let mut runtime = Runtime::new(scene(html)).unwrap();
            for _ in 0..2 {
                runtime.run_frame(Default::default()).unwrap();
                assert!(runtime.take_platform_view_commands().is_empty());
            }
            assert_eq!(
                &*errors.borrow(),
                &["HtmlElementView is only available on the web"]
            );
            assert!(created.borrow().is_empty());
            let tree = runtime.tree();
            let sibling = tree.element_with_key(&"sibling".into()).unwrap();
            assert_eq!(
                tree.element_bounds(sibling).unwrap().size,
                Size::new(100., 100.)
            );
            let unsupported = tree.element_with_key(&"browser view".into()).unwrap();
            assert_eq!(
                tree.element_bounds(unsupported).unwrap().size,
                Size::new(100., 100.)
            );

            runtime
                .schedule_update(
                    runtime.tree().root().unwrap(),
                    scene(SizedBox::shrink().into()),
                )
                .unwrap();
            runtime.run_frame(Default::default()).unwrap();
            assert!(
                runtime
                    .tree()
                    .element_with_key(&"browser view".into())
                    .is_none()
            );
            assert_eq!(
                runtime.tree().element_with_key(&"sibling".into()),
                Some(sibling)
            );
            assert!(runtime.take_platform_view_commands().is_empty());
            assert_eq!(errors.borrow().len(), 1);
        },
    );
}
