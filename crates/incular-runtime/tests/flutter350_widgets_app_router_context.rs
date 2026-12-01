use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    BasicRouterDelegate, Builder, ClosureRouteInformationParser, DefaultTextParagraph,
    DefaultTextStyle, Directionality, MemoryRouteInformationProvider, RouteInformation, Router,
    Stack, Text, TextStyle, Widget,
};

type Route = RouteInformation;
type Parser = ClosureRouteInformationParser<Route>;
type Delegate = BasicRouterDelegate<Route>;

fn uri(text: &str) -> Route {
    Route::from_uri(text)
}

struct Harness {
    runtime: Runtime,
    router: Widget,
    provider: MemoryRouteInformationProvider,
    delegate: Delegate,
    shown: Rc<RefCell<String>>,
}

fn wrap(router: Widget, max: usize) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        DefaultTextStyle::new(TextStyle::default(), router).max_lines(max),
    )
    .into()
}

impl Harness {
    fn new(mode: usize, parser: Parser, delegate_uses_context: bool) -> Self {
        let provider = MemoryRouteInformationProvider::new(uri("initial"));
        let shown = Rc::new(RefCell::new("waiting".to_owned()));
        let delegate = Delegate::new({
            let shown = shown.clone();
            move || {
                if delegate_uses_context {
                    Builder::new(|context| {
                        let style = context.depend_on::<DefaultTextParagraph>().unwrap();
                        Text::new(style.max_lines().unwrap().to_string()).into()
                    })
                    .into()
                } else {
                    Text::new(shown.borrow().clone()).into()
                }
            }
        });
        delegate.on_set_new_route_path({
            let shown = shown.clone();
            move |route| {
                shown.replace(route.uri().to_owned());
                Ok(())
            }
        });
        let router: Widget =
            Router::with_provider_parser(delegate.clone(), provider.clone(), parser).into();
        let runtime = Runtime::new(Stack::new([wrap(router.clone(), mode)]).into()).unwrap();
        Self {
            runtime,
            router,
            provider,
            delegate,
            shown,
        }
    }

    fn max_lines(&mut self, value: usize) {
        let root = self.runtime.tree().root().unwrap();
        self.runtime
            .tree_mut()
            .update(root, Stack::new([wrap(self.router.clone(), value)]).into())
            .unwrap();
    }

    fn frame(&mut self, label: &str) {
        self.runtime
            .run_frame(Constraints::tight(Size::new(500., 100.)))
            .unwrap();
        let labels: Vec<_> = self
            .runtime
            .tree()
            .semantics()
            .iter()
            .filter_map(|(_, node)| node.label.as_deref())
            .collect();
        assert_eq!(labels, [label]);
    }
}

#[test]
fn a_tracked_default_text_style_change_reparses_the_current_route() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let parser = Parser::with_dependencies(
        {
            let calls = calls.clone();
            move |_, context| {
                let lines = context
                    .depend_on::<DefaultTextParagraph>()
                    .unwrap()
                    .max_lines()
                    .unwrap();
                calls.borrow_mut().push(lines);
                Ok(uri(&lines.to_string()))
            }
        },
        |route| Ok(route.clone()),
    );
    let mut h = Harness::new(1, parser, false);
    h.frame("1");
    assert_eq!(*calls.borrow(), [1]);
    h.max_lines(2);
    h.frame("2");
    assert_eq!(*calls.borrow(), [1, 2]);
}

#[test]
fn untracked_default_text_style_lookup_does_not_reparse_on_change() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let parser = Parser::with_dependencies(
        {
            let calls = calls.clone();
            move |_, context| {
                let lines = context
                    .find::<DefaultTextParagraph>()
                    .unwrap()
                    .max_lines()
                    .unwrap();
                calls.borrow_mut().push(lines);
                Ok(uri(&lines.to_string()))
            }
        },
        |route| Ok(route.clone()),
    );
    let mut h = Harness::new(1, parser, false);
    h.frame("1");
    assert_eq!(*calls.borrow(), [1]);
    h.max_lines(2);
    h.frame("1");
    assert_eq!(*calls.borrow(), [1]);
}

#[test]
fn a_text_style_read_by_the_delegate_rebuilds_it_without_reparsing() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let parser = Parser::with_dependencies(
        {
            let calls = calls.clone();
            move |route, _| {
                calls.borrow_mut().push(route.uri().to_owned());
                Ok(route.clone())
            }
        },
        |route| Ok(route.clone()),
    );
    let mut h = Harness::new(1, parser, true);
    h.frame("1");
    h.max_lines(2);
    h.frame("2");
    assert_eq!(*calls.borrow(), ["initial"]);
}

#[test]
fn a_dependency_reparse_does_not_overwrite_a_same_frame_delegate_update() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let parser = Parser::with_dependencies(
        {
            let calls = calls.clone();
            move |route, context| {
                assert!(context.depend_on::<DefaultTextParagraph>().is_some());
                calls.borrow_mut().push(route.uri().to_owned());
                Ok(route.clone())
            }
        },
        |route| Ok(route.clone()),
    );
    let mut h = Harness::new(1, parser, false);
    h.frame("initial");
    h.shown.replace("update".into());
    h.delegate.set_configuration(uri("update"));
    h.max_lines(2);
    h.frame("update");
    assert_eq!(*calls.borrow(), ["initial", "update"]);
    use incular_widgets::RouterDelegate;
    assert_eq!(h.delegate.current_configuration().unwrap().uri(), "update");
}

#[test]
fn the_latest_platform_input_is_parsed_with_the_current_dependency_snapshot() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let parser = Parser::with_dependencies(
        {
            let calls = calls.clone();
            move |route, context| {
                let lines = context
                    .depend_on::<DefaultTextParagraph>()
                    .unwrap()
                    .max_lines()
                    .unwrap();
                calls.borrow_mut().push((route.uri().to_owned(), lines));
                Ok(route.clone())
            }
        },
        |route| Ok(route.clone()),
    );
    let mut h = Harness::new(1, parser, false);
    h.frame("initial");
    h.provider.set_value(uri("superseded"));
    h.provider.set_value(uri("latest"));
    h.max_lines(3);
    h.frame("latest");
    assert_eq!(
        *calls.borrow(),
        [("initial".into(), 1), ("latest".into(), 3)]
    );
}
