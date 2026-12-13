//! App-level validation of independent runtime router inputs.

use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    BasicRouterDelegate, MemoryRouteInformationProvider, RootBackButtonDispatcher, RouterConfig,
    RouterError, SizedBox, StringRouteInformationParser, WidgetsApp, WidgetsAppRouterOptions,
};

const CONFLICT: &str =
    "If the routerConfig is provided, all the other router delegates must not be provided";

#[test]
fn a_complete_router_config_rejects_each_separate_input_before_building() {
    let builds = Rc::new(Cell::new(0));
    let delegate = || {
        let builds = builds.clone();
        BasicRouterDelegate::<String>::new(move || {
            builds.set(builds.get() + 1);
            SizedBox::square(10.).into()
        })
    };
    for conflict in 0..4 {
        let mut parts = WidgetsAppRouterOptions {
            router_config: Some(RouterConfig::new(delegate())),
            ..Default::default()
        };
        match conflict {
            0 => parts.router_delegate = Some(Rc::new(delegate())),
            1 => {
                parts.route_information_provider =
                    Some(Rc::new(MemoryRouteInformationProvider::root()))
            }
            2 => parts.route_information_parser = Some(Rc::new(StringRouteInformationParser)),
            3 => parts.back_button_dispatcher = Some(RootBackButtonDispatcher::new().into()),
            _ => unreachable!(),
        }
        assert_eq!(
            WidgetsApp::try_router(parts).unwrap_err(),
            RouterError::InvalidConfiguration(CONFLICT.into())
        );
        assert_eq!(builds.get(), 0);
    }
    let parts = WidgetsAppRouterOptions {
        router_config: Some(RouterConfig::new(delegate())),
        ..Default::default()
    };
    let mut runtime = Runtime::new(WidgetsApp::try_router(parts).unwrap().into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(80., 80.)))
        .unwrap();
    assert_eq!(builds.get(), 1);
}

#[test]
fn independent_router_options_require_a_delegate_and_pair_an_explicit_provider() {
    let empty = WidgetsAppRouterOptions::<String>::default();
    assert_eq!(
        WidgetsApp::try_router(empty).unwrap_err(),
        RouterError::InvalidConfiguration(
            "Either one of routerDelegate or routerConfig must be provided".into()
        )
    );
    let options = WidgetsAppRouterOptions {
        router_delegate: Some(Rc::new(BasicRouterDelegate::<String>::new(|| {
            SizedBox::square(10.).into()
        }))),
        route_information_provider: Some(Rc::new(MemoryRouteInformationProvider::root())),
        ..Default::default()
    };
    assert_eq!(
        WidgetsApp::try_router(options).unwrap_err(),
        RouterError::InvalidConfiguration(
            "If routeInformationProvider is provided, routeInformationParser must also be provided"
                .into()
        )
    );
    let received = Rc::new(Cell::new(false));
    let delegate = BasicRouterDelegate::<String>::new(|| SizedBox::square(10.).into());
    delegate.on_set_new_route_path({
        let received = received.clone();
        move |route| {
            assert_eq!(route, "/");
            received.set(true);
            Ok(())
        }
    });
    let options = WidgetsAppRouterOptions {
        router_delegate: Some(Rc::new(delegate)),
        route_information_parser: Some(Rc::new(StringRouteInformationParser)),
        ..Default::default()
    };
    let mut runtime = Runtime::new(WidgetsApp::try_router(options).unwrap().into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(80., 80.)))
        .unwrap();
    assert!(received.get());
}
