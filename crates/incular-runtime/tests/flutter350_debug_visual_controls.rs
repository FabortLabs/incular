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
    list.expanded()
        .commands()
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

fn widgets_app_frame(show_banner: Option<bool>) -> DisplayList {
    let app = incular_widgets::WidgetsApp::new(Widget::box_(SIZE, Color::WHITE));
    let app = match show_banner {
        Some(show_banner) => app.checked_mode_banner(show_banner),
        None => app,
    };
    let mut app = Application::new(move |_| app.clone().into()).unwrap();
    let list = frame(&mut app);
    assert!(
        app.install_performance_overlay(app.primary_window())
            .is_err()
    );
    list
}

/// app_overrides_test.dart:22.
#[test]
fn widgets_app_default_paints_the_route_and_debug_banner_without_the_performance_overlay() {
    let default = widgets_app_frame(None);
    assert_eq!(fills(&default, Color::WHITE), 1);
    assert_eq!(
        fills(&default, BANNER_COLOR),
        usize::from(cfg!(debug_assertions))
    );
}

/// app_overrides_test.dart:52 and :64.
#[test]
fn widgets_app_banner_override_controls_the_debug_paint_without_hiding_the_route() {
    use incular_widgets::WidgetsApp;

    struct RestoreBannerOverride(bool);
    impl Drop for RestoreBannerOverride {
        fn drop(&mut self) {
            WidgetsApp::set_debug_allow_banner_override(self.0);
        }
    }

    assert!(WidgetsApp::debug_allow_banner_override());
    let _restore = RestoreBannerOverride(WidgetsApp::debug_allow_banner_override());

    WidgetsApp::set_debug_allow_banner_override(false);
    assert!(!WidgetsApp::debug_allow_banner_override());
    let disabled = widgets_app_frame(None);
    assert_eq!(fills(&disabled, Color::WHITE), 1);
    assert_eq!(fills(&disabled, BANNER_COLOR), 0);
    let mut standalone =
        Application::new(|_| CheckedModeBanner::new(Widget::box_(SIZE, Color::WHITE)).into())
            .unwrap();
    assert_eq!(
        fills(&frame(&mut standalone), BANNER_COLOR),
        usize::from(cfg!(debug_assertions))
    );

    WidgetsApp::set_debug_allow_banner_override(true);
    assert!(WidgetsApp::debug_allow_banner_override());
    let enabled = widgets_app_frame(None);
    assert_eq!(fills(&enabled, Color::WHITE), 1);
    assert_eq!(
        fills(&enabled, BANNER_COLOR),
        usize::from(cfg!(debug_assertions))
    );

    let opted_out = widgets_app_frame(Some(false));
    assert_eq!(fills(&opted_out, Color::WHITE), 1);
    assert_eq!(fills(&opted_out, BANNER_COLOR), 0);
}

fn live_widgets_app_overlay(show: bool) -> Application {
    Application::new(move |_| {
        incular_widgets::WidgetsApp::new(Widget::box_(SIZE, Color::WHITE))
            .show_performance_overlay(show)
            .into()
    })
    .unwrap()
}

fn performance_panels(list: &DisplayList) -> usize {
    use incular_rendering::Brush;

    list.expanded()
        .commands()
        .iter()
        .filter(|command| {
            matches!(
                command,
                PaintCommand::RRect { brush: Brush::Solid(color), .. }
                    if *color == Color::rgba(12, 14, 18, 216)
            )
        })
        .count()
}

/// app_overrides_test.dart:30 and :41.
#[test]
fn widgets_app_performance_override_mounts_a_real_panel_and_collects_metrics() {
    use incular_runtime::{ProfilerMode, RenderFrameMetrics};
    use incular_widgets::WidgetsApp;

    struct RestorePerformanceOverride(bool);
    impl Drop for RestorePerformanceOverride {
        fn drop(&mut self) {
            WidgetsApp::set_show_performance_overlay_override(self.0);
        }
    }

    assert!(!WidgetsApp::show_performance_overlay_override());
    let _restore = RestorePerformanceOverride(WidgetsApp::show_performance_overlay_override());

    WidgetsApp::set_show_performance_overlay_override(true);
    assert!(WidgetsApp::show_performance_overlay_override());
    let mut enabled = live_widgets_app_overlay(false);
    assert_eq!(enabled.profiler_mode(), ProfilerMode::Normal);
    let first = frame(&mut enabled);
    assert_eq!(performance_panels(&first), 1);
    assert_eq!(fills(&first, Color::WHITE), 1);
    assert_eq!(
        fills(&first, BANNER_COLOR),
        usize::from(cfg!(debug_assertions))
    );
    let enabled_window = enabled.primary_window();
    enabled.note_render_metrics(
        enabled_window,
        RenderFrameMetrics {
            draw_calls: 7,
            ..Default::default()
        },
        None,
    );
    assert_eq!(
        enabled.performance_hub().snapshot().windows[0]
            .render
            .draw_calls,
        7
    );
    let next = frame(&mut enabled);
    assert_eq!(performance_panels(&next), 1);

    WidgetsApp::set_show_performance_overlay_override(false);
    assert!(!WidgetsApp::show_performance_overlay_override());
    let mut disabled = live_widgets_app_overlay(false);
    let list = frame(&mut disabled);
    assert_eq!(performance_panels(&list), 0);
    assert_eq!(fills(&list, Color::WHITE), 1);
    assert_eq!(
        fills(&list, BANNER_COLOR),
        usize::from(cfg!(debug_assertions))
    );
    disabled.note_render_metrics(
        disabled.primary_window(),
        RenderFrameMetrics::default(),
        None,
    );
    assert!(disabled.performance_hub().snapshot().windows.is_empty());

    let mut opted_in = live_widgets_app_overlay(true);
    assert_eq!(performance_panels(&frame(&mut opted_in)), 1);
}
#[test]
fn removed_widgets_app_performance_overlay_releases_its_frame_observation() {
    use incular_runtime::Signal;
    use incular_widgets::WidgetsApp;

    let show = Signal::new(true);
    let mut app = Application::new({
        let show = show.clone();
        move |_| {
            WidgetsApp::new(Widget::box_(SIZE, Color::WHITE))
                .show_performance_overlay(show.get())
                .into()
        }
    })
    .unwrap();

    assert_eq!(performance_panels(&frame(&mut app)), 1);
    assert!(app.performance_hub().observed());
    assert!(show.set(false));
    assert_eq!(performance_panels(&frame(&mut app)), 0);
    assert!(
        !app.performance_hub().observed(),
        "a removed panel must not keep profiling active"
    );

    assert!(show.set(true));
    assert_eq!(performance_panels(&frame(&mut app)), 1);
    assert!(app.performance_hub().observed());
}

#[test]
fn live_performance_overlay_override_preserves_the_focused_route_and_does_not_wake_on_noops() {
    use std::{cell::Cell, rc::Rc};

    use incular_text::{TextEditingController, TextSelection};
    use incular_widgets::{EditableText, FocusNode, WidgetsApp};

    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            WidgetsApp::update_show_performance_overlay_override(self.0);
        }
    }
    let _reset = Reset(WidgetsApp::show_performance_overlay_override());
    WidgetsApp::update_show_performance_overlay_override(false);

    let focus = FocusNode::new();
    let editor = TextEditingController::with_text("retained");
    let mounts = Rc::new(Cell::new(0));
    let body = Widget::with_mounted_value(
        {
            let mounts = mounts.clone();
            move || mounts.set(mounts.get() + 1)
        },
        {
            let focus = focus.clone();
            let editor = editor.clone();
            move |_, _| {
                EditableText::new(editor.clone())
                    .focus_node(focus.clone())
                    .size(SIZE)
                    .into()
            }
        },
    );
    let mut app = Application::new(move |_| WidgetsApp::new(body.clone()).into()).unwrap();
    let window = app.primary_window();
    assert_eq!(performance_panels(&frame(&mut app)), 0);
    focus.request_focus();
    let _ = frame(&mut app);
    assert!(focus.has_primary_focus());
    editor.set_selection(TextSelection::collapsed(3));
    let _ = frame(&mut app);
    assert_eq!(mounts.get(), 1);
    assert!(!app.frame_requested(window));

    assert!(!WidgetsApp::update_show_performance_overlay_override(false));
    assert!(!app.frame_requested(window));

    for (enabled, panel_count) in [(true, 1), (false, 0)] {
        assert!(WidgetsApp::update_show_performance_overlay_override(
            enabled
        ));
        assert!(app.frame_requested(window));
        assert_eq!(performance_panels(&frame(&mut app)), panel_count);
        assert!(focus.has_primary_focus());
        assert_eq!(editor.selection(), TextSelection::collapsed(3));
        assert_eq!(mounts.get(), 1);
        assert!(!WidgetsApp::update_show_performance_overlay_override(
            enabled
        ));
    }
}

#[test]
#[cfg(debug_assertions)]
fn live_debug_banner_only_changes_opted_in_apps_and_does_not_intercept_clicks() {
    use std::{cell::Cell, rc::Rc};

    use incular_core::{InputEvent, Offset, PointerPhase};
    use incular_platform::{PlatformEvent, WindowEvent};
    use incular_widgets::{GestureDetector, WidgetsApp};

    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            WidgetsApp::update_debug_allow_banner_override(self.0);
        }
    }
    let _reset = Reset(WidgetsApp::debug_allow_banner_override());
    WidgetsApp::update_debug_allow_banner_override(true);

    let taps = Rc::new(Cell::new(0));
    let mounts = Rc::new(Cell::new(0));
    let body = Widget::with_mounted_value(
        {
            let mounts = mounts.clone();
            move || mounts.set(mounts.get() + 1)
        },
        {
            let taps = taps.clone();
            move |_, _| {
                GestureDetector::new(Widget::box_(SIZE, Color::WHITE))
                    .on_tap({
                        let taps = taps.clone();
                        move || taps.set(taps.get() + 1)
                    })
                    .into()
            }
        },
    );
    let mut app = Application::new(move |_| WidgetsApp::new(body.clone()).into()).unwrap();
    let mut opted_out = Application::new(|_| {
        WidgetsApp::new(Widget::box_(SIZE, Color::WHITE))
            .checked_mode_banner(false)
            .into()
    })
    .unwrap();
    let mut standalone =
        Application::new(|_| CheckedModeBanner::new(Widget::box_(SIZE, Color::WHITE)).into())
            .unwrap();
    let window = app.primary_window();
    assert_eq!(fills(&frame(&mut app), BANNER_COLOR), 1);
    assert_eq!(fills(&frame(&mut opted_out), BANNER_COLOR), 0);
    assert_eq!(fills(&frame(&mut standalone), BANNER_COLOR), 1);
    assert!(!WidgetsApp::update_debug_allow_banner_override(true));
    assert!(!app.frame_requested(window));

    for (allow, count) in [(false, 0), (true, 1)] {
        assert!(WidgetsApp::update_debug_allow_banner_override(allow));
        assert!(app.frame_requested(window));
        assert!(!opted_out.frame_requested(opted_out.primary_window()));
        assert!(!standalone.frame_requested(standalone.primary_window()));
        let image = frame(&mut app);
        assert_eq!(fills(&image, BANNER_COLOR), count);
        assert_eq!(fills(&image, Color::WHITE), 1);
        assert_eq!(mounts.get(), 1);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            app.handle_window_event(WindowEvent::platform(
                window,
                PlatformEvent::Input(InputEvent::Pointer {
                    phase,
                    position: Offset::new(SIZE.width - 18., 7.),
                }),
            ));
        }
    }
    assert_eq!(taps.get(), 2);
}
