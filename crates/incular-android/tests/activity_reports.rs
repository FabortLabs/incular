//! What the activity reports in arrays and strings, and the codes it gets back.

use incular_android::activity_reports::{
    SettingsReport, ViewportReport, misspellings, pointer_icon, process_text_actions,
    requested_orientation, system_ui_mode,
};
use incular_config::{Brightness, DisplayFeatureState, DisplayFeatureType, EdgeInsets};
use incular_core::{Offset, Size};
use incular_mobile::{MobileEnvironment, MouseCursor};
use incular_platform::{DeviceOrientation, SystemUiMode};

#[test]
fn a_viewport_is_reported_in_logical_pixels() {
    let report = ViewportReport::from_values(&[
        0, 48, 0, 96,  // bars
        600, // keyboard
        20, 48, 20, 64, // gestures
        80, 80, 0, 0, // corners
        500, 0, 520, 1000, 2, 2, // a hinge, half opened
        200, 0, 300, 48, 3, 0, // a camera
    ])
    .unwrap();
    let mut environment = MobileEnvironment::default();
    report.apply(2.0, &mut environment);
    assert_eq!(
        environment.view_padding,
        EdgeInsets {
            left: 0.,
            top: 24.,
            right: 0.,
            bottom: 48.
        }
    );
    assert_eq!(environment.view_insets.bottom, 300.);
    assert_eq!(environment.system_gesture_insets.left, 10.);
    let corners = environment.display_corner_radii.unwrap();
    assert_eq!(corners.top_right, Size::new(40., 40.));
    assert_eq!(corners.bottom_right, Size::ZERO);
    let [hinge, camera] = environment.display_features[..] else {
        panic!("{:?}", environment.display_features);
    };
    assert_eq!(hinge.kind, DisplayFeatureType::Hinge);
    assert_eq!(hinge.state, DisplayFeatureState::PostureHalfOpened);
    assert_eq!(hinge.bounds.origin, Offset::new(250., 0.));
    assert_eq!(hinge.bounds.size, Size::new(10., 500.));
    assert_eq!(camera.kind, DisplayFeatureType::Cutout);
    assert_eq!(camera.state, DisplayFeatureState::Unknown);
}

#[test]
fn unknown_corners_and_short_reports_are_left_out() {
    let mut values = [0; 13];
    values[9] = -1;
    let mut environment = MobileEnvironment::default();
    ViewportReport::from_values(&values)
        .unwrap()
        .apply(1.0, &mut environment);
    assert_eq!(environment.display_corner_radii, None);
    assert!(ViewportReport::from_values(&values[..12]).is_none());
}

#[test]
fn each_setting_has_its_own_bit() {
    let apply = |flags| {
        let mut environment = MobileEnvironment::default();
        SettingsReport {
            flags,
            text_scale: 1.5,
            touch_slop: 24,
        }
        .apply(3.0, &mut environment);
        environment
    };
    let plain = apply(0);
    assert_eq!(plain.brightness, Some(Brightness::Light));
    assert_eq!(plain.text_scale, Some(1.5));
    assert_eq!(plain.gesture_settings.touch_slop, Some(8.));
    let changes: [fn(&MobileEnvironment) -> bool; 7] = [
        |e| e.brightness == Some(Brightness::Dark),
        |e| e.bold_text == Some(true),
        |e| e.disable_animations == Some(true) && e.reduced_motion == Some(true),
        |e| e.briefly_show_password == Some(true),
        |e| e.always_use_24_hour_format,
        |e| e.invert_colors,
        |e| e.high_contrast,
    ];
    for bit in 0..changes.len() {
        let environment = apply(1 << bit);
        let set: Vec<_> = changes.iter().map(|is_set| is_set(&environment)).collect();
        let expected: Vec<_> = (0..changes.len()).map(|at| at == bit).collect();
        assert_eq!(set, expected);
    }
}

#[test]
fn text_actions_and_misspellings_are_read_from_records() {
    let actions = process_text_actions("app.Translate\u{1f}Translate\u{1e}app.Define\u{1f}Define");
    assert_eq!(actions.len(), 2);
    assert_eq!(actions[1].id, "app.Define");
    assert_eq!(actions[1].label, "Define");
    assert!(process_text_actions("").is_empty());

    // The emoji takes two UTF-16 units and four bytes.
    let text = "🙂 helo wrld";
    let words = misspellings(
        text,
        "3\u{1f}7\u{1f}hello\u{1f}help\u{1e}8\u{1f}12\u{1f}world",
    );
    assert_eq!(&text[words[0].range.clone()], "helo");
    assert_eq!(words[0].suggestions, ["hello", "help"]);
    assert_eq!(&text[words[1].range.clone()], "wrld");
    assert!(misspellings(text, "").is_empty());
}

#[test]
fn rotations_android_cannot_describe_fall_back_to_the_first() {
    use DeviceOrientation::{LandscapeLeft, LandscapeRight, PortraitDown, PortraitUp};
    for (orientations, expected) in [
        (vec![], -1),
        (vec![PortraitUp], 1),
        (vec![LandscapeLeft], 0),
        (vec![PortraitDown], 9),
        (vec![LandscapeRight], 8),
        (vec![PortraitUp, PortraitDown], 12),
        (vec![LandscapeLeft, LandscapeRight], 11),
        (vec![PortraitUp, LandscapeLeft, LandscapeRight], 2),
        (
            vec![PortraitUp, LandscapeLeft, PortraitDown, LandscapeRight],
            13,
        ),
        (vec![LandscapeRight, PortraitUp], 8),
        (vec![PortraitDown, LandscapeLeft], 9),
    ] {
        assert_eq!(
            requested_orientation(&orientations),
            expected,
            "{orientations:?}"
        );
    }
}

#[test]
fn modes_and_cursors_map_to_android_codes() {
    assert_eq!(system_ui_mode(SystemUiMode::ImmersiveSticky), Some(2));
    assert_eq!(system_ui_mode(SystemUiMode::Manual), None);
    assert_eq!(pointer_icon(MouseCursor::Hidden), Some(0));
    assert_eq!(pointer_icon(MouseCursor::Click), Some(1002));
    assert_eq!(pointer_icon(MouseCursor::Uncontrolled), None);
}
