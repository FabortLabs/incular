use std::time::Instant;

use incular_config::{Brightness, Constraints, RuntimeEnvironment};
use incular_core::{Color, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Application;
use incular_widgets::{CheckedModeBanner, Widget};

const SIZE: Size = Size {
    width: 128.,
    height: 80.,
};
const BANNER_COLOR: Color = Color::rgba(183, 28, 28, 160);

fn frame(app: &mut Application) -> DisplayList {
    app.run_window_frame_at(
        app.primary_window(),
        Constraints::tight(SIZE),
        Instant::now(),
    )
    .unwrap()
    .expect("frame rendered")
    .0
}

fn fills(list: &DisplayList, match_color: Color) -> usize {
    list.commands()
        .iter()
        .filter(
            |command| matches!(command, PaintCommand::Rect { color, .. } if *color == match_color),
        )
        .count()
}

#[test]
fn default_brightness_is_light_and_an_explicit_view_override_repaints() {
    let mut app = Application::new(|context| {
        let fill = match context.brightness() {
            Brightness::Light => Color::WHITE,
            Brightness::Dark => Color::BLACK,
        };
        Widget::box_(SIZE, fill)
    })
    .unwrap();
    let default = frame(&mut app);
    assert_eq!(
        (fills(&default, Color::WHITE), fills(&default, Color::BLACK)),
        (1, 0)
    );

    let window = app.primary_window();
    let mut override_ = RuntimeEnvironment {
        brightness: Brightness::Dark,
        ..RuntimeEnvironment::default()
    };
    assert!(app.set_window_environment(window, override_.clone()));
    assert!(app.frame_requested(window));
    let dark = frame(&mut app);
    assert_eq!(
        (fills(&dark, Color::WHITE), fills(&dark, Color::BLACK)),
        (0, 1)
    );
    assert!(!app.set_window_environment(window, override_.clone()));
    assert!(!app.frame_requested(window));
    override_.brightness = Brightness::Light;
    assert!(app.set_window_environment(window, override_));
    let restored = frame(&mut app);
    assert_eq!(
        (
            fills(&restored, Color::WHITE),
            fills(&restored, Color::BLACK)
        ),
        (1, 0)
    );
}

#[test]
fn diagnostic_banner_draws_only_when_explicitly_mounted_in_a_debug_build() {
    let mut plain = Application::new(|_| Widget::box_(SIZE, Color::WHITE)).unwrap();
    let mut checked =
        Application::new(|_| CheckedModeBanner::new(Widget::box_(SIZE, Color::WHITE)).into())
            .unwrap();
    let plain = frame(&mut plain);
    let checked = frame(&mut checked);
    assert_eq!(fills(&plain, BANNER_COLOR), 0);
    assert_eq!(fills(&plain, Color::WHITE), 1);
    assert_eq!(fills(&checked, Color::WHITE), 1);
    assert_eq!(
        fills(&checked, BANNER_COLOR),
        usize::from(cfg!(debug_assertions))
    );
}
