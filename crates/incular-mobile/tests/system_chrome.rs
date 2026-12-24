//! What the app asks of the phone's own interface reaches the shell, in
//! order, and the phone's answers reach the app.

use incular_core::{Color, Size};
use incular_mobile::{MobileEngine, SystemChromeCommand};
use incular_platform::{
    ApplicationSwitcherDescription, DeviceOrientation, SystemUiMode, SystemUiOverlay, WindowKind,
};
use incular_runtime::{Application, RuntimeWake};
use incular_widgets::Widget;
use std::{cell::RefCell, rc::Rc, sync::Arc};

struct Asleep;

impl RuntimeWake for Asleep {
    fn wake(&self) {}
}

fn engine() -> MobileEngine {
    let application =
        Application::new(|_| Widget::box_(Size::new(40., 40.), Color::WHITE)).unwrap();
    MobileEngine::new(application, Arc::new(Asleep))
}

#[test]
fn requests_reach_the_shell_in_order() {
    let mut engine = engine();
    let id = engine.window_id().unwrap();
    assert_eq!(
        engine.application_mut().window_kind(id),
        Some(WindowKind::Regular)
    );
    let window = engine.application_mut().window_handle(id).unwrap();
    let orientations = vec![DeviceOrientation::LandscapeLeft];
    drop(
        window
            .set_preferred_orientations(orientations.clone())
            .unwrap(),
    );
    drop(window.set_system_ui_mode(SystemUiMode::Immersive).unwrap());
    drop(
        window
            .set_system_ui_overlays([SystemUiOverlay::Top])
            .unwrap(),
    );
    drop(window.restore_system_ui_overlays().unwrap());
    let description = ApplicationSwitcherDescription {
        label: Some("Notes".into()),
        primary_color: None,
    };
    drop(
        window
            .set_switcher_description(description.clone())
            .unwrap(),
    );
    engine.process_runtime_work();
    assert_eq!(
        engine.take_system_chrome_commands(),
        [
            SystemChromeCommand::PreferredOrientations(orientations),
            SystemChromeCommand::UiMode(SystemUiMode::Immersive),
            SystemChromeCommand::UiOverlays(vec![SystemUiOverlay::Top]),
            SystemChromeCommand::RestoreUiOverlays,
            SystemChromeCommand::SwitcherDescription(description),
        ]
    );
    assert!(engine.take_system_chrome_commands().is_empty());
}

#[test]
fn observers_hear_when_the_user_brings_the_bars_back() {
    let mut engine = engine();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let subscription = engine.application_mut().observe_system_ui_change({
        let seen = seen.clone();
        move |visible| seen.borrow_mut().push(visible)
    });
    engine.system_ui_changed(true);
    engine.system_ui_changed(false);
    drop(subscription);
    engine.system_ui_changed(true);
    assert_eq!(*seen.borrow(), [true, false]);
}
