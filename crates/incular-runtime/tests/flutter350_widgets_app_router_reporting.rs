use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    time::Duration,
};

use incular_config::Constraints;
use incular_core::{InputEvent, PointerPhase};
use incular_core::{Offset, Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    BasicRouterDelegate, Builder, ClosureRouteInformationParser, GestureDetector, HitTestBehavior,
    MemoryRouteInformationProvider, RootBackButtonDispatcher, RouteInformation,
    RouteInformationParser, RouteInformationReportingType as Reporting, Router, RouterConfig,
    SizedBox, Stack, Text, Widget, WidgetsApp,
};
use serde_json::json;

type Delegate = BasicRouterDelegate<RouteInformation>;
type Slot<T> = Rc<RefCell<T>>;
type ButtonCommand = (Reporting, Option<RouteInformation>);

struct Harness {
    runtime: Runtime,
    provider: MemoryRouteInformationProvider,
    delegate: Rc<Delegate>,
    dispatcher: RootBackButtonDispatcher,
    displayed: Slot<RouteInformation>,
    command: Slot<Option<ButtonCommand>>,
    retained_widget: Widget,
    now: Instant,
}

fn show(delegate: &Delegate, display: &Slot<RouteInformation>, route: RouteInformation) {
    display.replace(route.clone());
    delegate.set_configuration(route);
}

impl Harness {
    fn new(initial: RouteInformation) -> Self {
        Self::with_parser(
            initial,
            ClosureRouteInformationParser::<RouteInformation>::new(
                |route| Ok(route.clone()),
                |route| Ok(route.clone()),
            ),
        )
    }

    fn with_parser(
        initial: RouteInformation,
        parser: impl RouteInformationParser<RouteInformation>,
    ) -> Self {
        let display = Rc::new(RefCell::new(initial.clone()));
        let command = Rc::new(RefCell::new(None::<ButtonCommand>));
        let delegate_slot = Rc::new(RefCell::new(Weak::<Delegate>::new()));
        let delegate = Rc::new(Delegate::new({
            let display = display.clone();
            let command = command.clone();
            let delegate_slot = delegate_slot.clone();
            move || {
                let text = display.borrow().uri().to_owned();
                let display = display.clone();
                let command = command.clone();
                let delegate_slot = delegate_slot.clone();
                Builder::new(move |context| {
                    let history = Router::<RouteInformation>::history_of(context);
                    let display = display.clone();
                    let command = command.clone();
                    let delegate_slot = delegate_slot.clone();
                    GestureDetector::new(
                        SizedBox::new()
                            .width(500.)
                            .height(100.)
                            .child(Text::new(text.clone())),
                    )
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap(move || {
                        let (mode, value) = command.borrow_mut().take().unwrap();
                        let perform = || {
                            if let Some(value) = value {
                                show(&delegate_slot.borrow().upgrade().unwrap(), &display, value);
                            }
                        };
                        match mode {
                            Reporting::None => perform(),
                            Reporting::Neglect => history.neglect(perform),
                            Reporting::Navigate => history.navigate(perform),
                        }
                    })
                    .into()
                })
                .into()
            }
        }));
        delegate_slot.replace(Rc::downgrade(&delegate));
        delegate.on_set_new_route_path({
            let display = display.clone();
            move |route| {
                display.replace(route);
                Ok(())
            }
        });
        delegate.on_pop_route({
            let delegate = Rc::downgrade(&delegate);
            let display = display.clone();
            move || {
                show(
                    &delegate.upgrade().unwrap(),
                    &display,
                    RouteInformation::from_uri("popped"),
                );
                true
            }
        });
        let dispatcher = RootBackButtonDispatcher::new();
        let provider = MemoryRouteInformationProvider::new(initial);
        let config = RouterConfig::try_from_parts(
            delegate.clone(),
            Some(Rc::new(provider.clone())),
            Some(Rc::new(parser)),
        )
        .unwrap()
        .with_back_button_dispatcher(dispatcher.clone());
        let retained_widget: Widget = WidgetsApp::router(Router::from_config(config)).into();
        let runtime = Runtime::new(Stack::new([retained_widget.clone()]).into()).unwrap();
        Self {
            runtime,
            provider,
            delegate,
            dispatcher,
            displayed: display,
            command,
            retained_widget,
            now: Instant::now(),
        }
    }

    fn draw(&mut self, label: &str) {
        self.draw_frame();
        let labels: Vec<_> = self
            .runtime
            .tree()
            .semantics()
            .iter()
            .filter_map(|(_, node)| node.label.as_deref())
            .collect();
        assert_eq!(labels, [label]);
    }

    fn draw_frame(&mut self) {
        self.now += Duration::from_millis(100);
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(500., 100.)), self.now)
            .unwrap();
    }

    fn tap(&mut self, mode: Reporting, route: Option<RouteInformation>) {
        self.command.replace(Some((mode, route)));
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            self.now += Duration::from_millis(1);
            self.runtime.handle_input_at(
                InputEvent::Pointer {
                    phase,
                    position: Offset::new(25., 25.),
                },
                self.now,
            );
        }
        assert!(
            self.command.borrow().is_none(),
            "the mounted button did not receive the tap"
        );
        assert!(
            self.provider.reports().is_empty(),
            "report ran before the frame"
        );
    }

    fn update(&self, route: RouteInformation) {
        show(&self.delegate, &self.displayed, route);
        assert!(
            self.provider.reports().is_empty(),
            "report ran before the frame"
        );
    }

    fn expect_report(&self, expected: &RouteInformation, mode: Reporting) {
        assert_eq!(self.provider.reports(), [(expected.clone(), mode)]);
        assert_eq!(
            &incular_widgets::RouteInformationProvider::value(&self.provider),
            expected
        );
        self.provider.clear_reports();
    }
}

#[test]
fn a_router_reports_initial_changes_state_only_changes_and_pop_once_per_frame() {
    let initial = RouteInformation::from_uri("initial");
    let mut test = Harness::new(initial.clone());
    assert!(test.provider.reports().is_empty());
    test.draw("initial");
    test.expect_report(&initial, Reporting::None);

    let update = RouteInformation::from_uri("update");
    test.update(update.clone());
    test.draw("update");
    test.expect_report(&update, Reporting::None);

    let changed_state = update.map_state(Some(json!("another state")));
    test.update(changed_state.clone());
    test.draw("update");
    test.expect_report(&changed_state, Reporting::None);

    assert!(test.dispatcher.dispatch_back());
    assert!(test.provider.reports().is_empty());
    test.draw("popped");
    test.expect_report(&RouteInformation::from_uri("popped"), Reporting::None);
}

#[test]
fn explicit_neglect_and_same_route_navigation_report_their_exact_modes() {
    let initial = RouteInformation::from_uri("initial");
    let update = RouteInformation::from_uri("update");
    let mut test = Harness::new(initial.clone());
    test.draw("initial");
    test.expect_report(&initial, Reporting::None);

    test.tap(Reporting::Neglect, Some(update.clone()));
    test.draw("update");
    test.expect_report(&update, Reporting::Neglect);

    test.tap(Reporting::Navigate, None);
    test.draw("update");
    test.expect_report(&update, Reporting::Navigate);

    test.draw("update");
    assert!(test.provider.reports().is_empty());
}

#[test]
fn a_neglected_location_still_updates_the_route_information_provider() {
    let initial = RouteInformation::from_uri("initial");
    let update = RouteInformation::from_uri("update");
    let mut test = Harness::new(initial.clone());
    test.draw("initial");
    test.expect_report(&initial, Reporting::None);
    test.tap(Reporting::Neglect, Some(update.clone()));
    test.draw("update");
    test.expect_report(&update, Reporting::Neglect);
}

#[test]
fn a_state_only_button_update_is_reported_as_implicit() {
    let initial = RouteInformation::with_uri_state("initial", Some(json!("state1")));
    let update = initial.clone().map_state(Some(json!("state2")));
    let mut test = Harness::new(initial.clone());
    test.draw("initial");
    test.expect_report(&initial, Reporting::None);
    test.tap(Reporting::None, Some(update.clone()));
    test.draw("initial");
    test.expect_report(&update, Reporting::None);
}

#[test]
fn only_the_latest_update_in_a_frame_is_reported_and_a_removed_router_cannot_report() {
    let initial = RouteInformation::from_uri("initial");
    let latest = RouteInformation::from_uri("latest");
    let mut test = Harness::new(initial.clone());
    test.draw("initial");
    test.expect_report(&initial, Reporting::None);
    test.update(RouteInformation::from_uri("intermediate"));
    test.update(latest.clone());
    test.draw("latest");
    test.expect_report(&latest, Reporting::None);

    test.update(RouteInformation::from_uri("not mounted"));
    let root = test.runtime.tree().root().unwrap();
    test.runtime
        .tree_mut()
        .update(root, Stack::new(Vec::<Widget>::new()).into())
        .unwrap();
    test.draw_frame();
    assert!(test.provider.reports().is_empty());
    drop(test.retained_widget);
}

#[test]
fn a_platform_route_redirect_reports_the_destination_instead_of_the_original_url() {
    let home = RouteInformation::from_uri("/home");
    let mut test = Harness::with_parser(
        home.clone(),
        ClosureRouteInformationParser::new(
            |route| {
                Ok(if route.uri() == "/doesNotExist" {
                    RouteInformation::from_uri("/404")
                } else {
                    route.clone()
                })
            },
            |route| Ok(route.clone()),
        ),
    );
    test.draw("/home");
    test.expect_report(&home, Reporting::None);

    test.provider
        .set_value(RouteInformation::from_uri("/doesNotExist"));
    assert!(test.provider.reports().is_empty());
    test.draw("/404");
    test.expect_report(&RouteInformation::from_uri("/404"), Reporting::None);
}
