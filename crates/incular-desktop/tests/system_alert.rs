//! Desktop system sounds play only alerts, per window.

use incular_desktop::bind_desktop_system_alert;
use incular_platform::{
    SystemSoundType::{Alert, Click, Tick},
    WindowOptions,
};
use incular_runtime::Application;
use incular_widgets::SizedBox;
use std::{cell::Cell, rc::Rc};

#[test]
fn desktop_alerts_are_window_local_and_close_unbinds_only_the_closed_host() {
    let mut application = Application::new(|_| SizedBox::new().into()).unwrap();
    let primary = application.primary_window();
    let other = application
        .open_window(WindowOptions::new("other"), SizedBox::new().into())
        .unwrap();
    let sound = application.window_system_sound(primary).unwrap();
    let other_sound = application.window_system_sound(other.id()).unwrap();
    let alerts = Rc::new(Cell::new(0));
    let other_alerts = Rc::new(Cell::new(0));
    for (sound, count) in [(&sound, &alerts), (&other_sound, &other_alerts)] {
        bind_desktop_system_alert(sound, {
            let count = count.clone();
            move || count.set(count.get() + 1)
        });
        sound.play(Click);
        sound.play(Tick);
        assert_eq!(count.get(), 0);
    }
    sound.play(Alert);
    assert_eq!((alerts.get(), other_alerts.get()), (1, 0));
    assert!(application.close_window(primary));
    sound.play(Alert); // A caller can retain its service after close.
    other_sound.play(Alert);
    assert_eq!((alerts.get(), other_alerts.get()), (1, 1));
}
