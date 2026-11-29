//! Headless system-overlay style lookup against pinned Flutter 3.50.0
//! rendering/view_chrome_style_test.dart. Asserts the style for the host,
//! not native status/nav bar drawing or platform-channel updates.

use incular_config::{Alignment, Constraints, EdgeInsets, RuntimeEnvironment, TargetPlatform};
use incular_core::{Color, Size};
use incular_platform::SystemUiOverlayStyle;
use incular_runtime::Runtime;
use incular_widgets::{
    Align, AnnotatedRegion, ClipRRect, ColoredBox, Column, Expanded, Positioned, SizedBox, Stack,
    Widget,
};

const BLUE: Color = Color::rgba(0x21, 0x96, 0xf3, 0xff);
const GREEN: Color = Color::rgba(0x4c, 0xaf, 0x50, 0xff);

const VIEW_PADDING: EdgeInsets = EdgeInsets {
    left: 0.,
    top: 25.,
    right: 0.,
    bottom: 54.,
};

fn style_for_host(root: impl Into<Widget>) -> Option<SystemUiOverlayStyle> {
    style_for_target(root, TargetPlatform::Android, 2., VIEW_PADDING)
}

fn style_for_target(
    root: impl Into<Widget>,
    platform: TargetPlatform,
    scale: f64,
    padding: EdgeInsets,
) -> Option<SystemUiOverlayStyle> {
    let size = Size::new(480., 960.);
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.set_text_target_platform(platform);
    runtime.set_environment(RuntimeEnvironment {
        viewport: size,
        physical_width: (480. * scale) as u32,
        physical_height: (960. * scale) as u32,
        scale_factor: scale,
        safe_insets: padding,
        view_padding: VIEW_PADDING,
        ..RuntimeEnvironment::default()
    });
    runtime.run_frame(Constraints::tight(size)).unwrap();
    runtime.take_system_ui_overlay_style()
}

fn top_style(platform: TargetPlatform, height: f32) -> Option<Color> {
    let annotation = AnnotatedRegion::new(
        SystemUiOverlayStyle {
            status_bar_color: Some(BLUE),
            ..SystemUiOverlayStyle::default()
        },
        SizedBox::new().width(100.).height(height),
    );
    style_for_target(
        Align::new(Alignment::TOP_CENTER, annotation),
        platform,
        2.,
        VIEW_PADDING,
    )
    .and_then(|style| style.status_bar_color)
}

// Upstream :68, Android and iOS variants. 11.5 is below the 12.5 center.
#[test]
fn status_bar_color_is_not_applied_when_annotation_stops_before_center() {
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::Fuchsia,
    ] {
        assert_eq!(top_style(platform, 25. / 2. - 1.), None, "{platform:?}");
    }
}

// Upstream :89, Android and iOS variants. 13.5 crosses the 12.5 center.
#[test]
fn status_bar_color_is_applied_when_annotation_reaches_past_center() {
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::Fuchsia,
    ] {
        assert_eq!(
            top_style(platform, 25. / 2. + 1.),
            Some(BLUE),
            "{platform:?}"
        );
    }
}

// Upstream :194 Android variant, comparing the merged style payload prior
// to the host deciding which fields the native platform can actually apply.
#[test]
fn upper_and_lower_annotations_supply_their_own_system_bar_colors() {
    let annotation = |color| -> Widget {
        Expanded::new(AnnotatedRegion::new(
            SystemUiOverlayStyle {
                status_bar_color: Some(color),
                system_navigation_bar_color: Some(color),
                ..SystemUiOverlayStyle::default()
            },
            SizedBox::expand(),
        ))
        .into()
    };
    let style =
        style_for_host(Column::new([annotation(BLUE), annotation(GREEN)])).expect("style for host");
    assert_eq!(style.status_bar_color, Some(BLUE));
    assert_eq!(style.system_navigation_bar_color, Some(GREEN));
}

#[test]
fn status_bar_metadata_ignores_a_visually_clipped_foreground_corner() {
    let region = |color| {
        AnnotatedRegion::new(
            SystemUiOverlayStyle {
                status_bar_color: Some(color),
                ..SystemUiOverlayStyle::default()
            },
            ColoredBox::new(color, SizedBox::expand()),
        )
    };
    // The system samples (240, 12.5). The foreground's bounding box
    // contains that point in both runs; its actual rounded area only
    // contains the point in the second.
    for (inset, expected) in [(1., BLUE), (6., GREEN)] {
        let front = Positioned::new(ClipRRect::new(8., region(GREEN)))
            .left(240. - inset)
            .top(12.5 - inset)
            .width(20.)
            .height(20.);
        let style = style_for_host(Stack::new([Widget::from(region(BLUE)), front.into()]))
            .expect("style for host");
        assert_eq!(style.status_bar_color, Some(expected));
    }
}

fn nav_region(height: f32) -> Widget {
    Align::new(
        Alignment::BOTTOM_CENTER,
        AnnotatedRegion::new(
            SystemUiOverlayStyle {
                system_navigation_bar_color: Some(BLUE),
                system_navigation_bar_divider_color: Some(GREEN),
                system_navigation_bar_contrast_enforced: Some(false),
                system_navigation_bar_icon_brightness: Some(incular_config::Brightness::Light),
                ..SystemUiOverlayStyle::default()
            },
            SizedBox::new().width(100.).height(height),
        ),
    )
    .into()
}

#[test]
fn annotations_do_not_invent_a_style_or_publish_navigation_fields_off_android() {
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::Fuchsia,
    ] {
        assert_eq!(
            style_for_target(SizedBox::expand(), platform, 2., VIEW_PADDING),
            None,
        );
        let configured = SystemUiOverlayStyle {
            status_bar_color: Some(BLUE),
            system_navigation_bar_color: Some(GREEN),
            system_navigation_bar_divider_color: Some(BLUE),
            system_navigation_bar_contrast_enforced: Some(false),
            system_navigation_bar_icon_brightness: Some(incular_config::Brightness::Light),
            ..SystemUiOverlayStyle::default()
        };
        let measured = style_for_target(
            AnnotatedRegion::new(configured, SizedBox::expand()),
            platform,
            2.,
            VIEW_PADDING,
        )
        .unwrap();
        let expected = if platform == TargetPlatform::Android {
            configured
        } else {
            SystemUiOverlayStyle {
                status_bar_color: Some(BLUE),
                ..SystemUiOverlayStyle::default()
            }
        };
        assert_eq!(measured, expected, "{platform:?}");
    }
    assert_eq!(
        style_for_target(nav_region(40.), TargetPlatform::Ios, 2., VIEW_PADDING),
        None,
        "a navigation-only lower annotation on iOS is not sampled",
    );
}

#[test]
fn android_navigation_probes_the_last_physical_row_and_current_window_padding() {
    for (height, expected) in [(26., None), (28., Some(BLUE))] {
        assert_eq!(
            style_for_host(nav_region(height)).and_then(|s| s.system_navigation_bar_color),
            expected,
        );
    }
    for scale in [1., 2., 4.] {
        let edge = 27. + (1. / scale) as f32;
        for (delta, expected) in [(-0.125, None), (0., Some(BLUE)), (0.125, Some(BLUE))] {
            assert_eq!(
                style_for_target(
                    nav_region(edge + delta),
                    TargetPlatform::Android,
                    scale,
                    VIEW_PADDING
                )
                .and_then(|style| style.system_navigation_bar_color),
                expected,
                "DPR {scale}, edge offset {delta}",
            );
        }
    }
    let obscured_bottom = EdgeInsets {
        bottom: 0.,
        ..VIEW_PADDING
    };
    assert_eq!(
        style_for_target(nav_region(2.), TargetPlatform::Android, 2., obscured_bottom)
            .and_then(|style| style.system_navigation_bar_color),
        Some(BLUE),
        "current window padding, rather than permanent view padding, moves the sample",
    );
}

// Upstream :230 and :258: when only one sample has an annotated
// region, Android takes both groups of style properties from it.
#[test]
fn a_single_android_annotation_supplies_both_style_groups() {
    for (upper, color) in [(true, BLUE), (false, GREEN)] {
        let specified = SystemUiOverlayStyle {
            status_bar_color: Some(color),
            system_navigation_bar_color: Some(color),
            ..SystemUiOverlayStyle::default()
        };
        let annotated: Widget =
            Expanded::new(AnnotatedRegion::new(specified, SizedBox::expand())).into();
        let empty: Widget = Expanded::new(SizedBox::expand()).into();
        let children = if upper {
            [annotated, empty]
        } else {
            [empty, annotated]
        };
        assert_eq!(style_for_host(Column::new(children)), Some(specified));
    }
}
